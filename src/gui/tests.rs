use super::*;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::{net::TcpListener, time::sleep};
use tokio_tungstenite::{accept_async, tungstenite::Message};

fn frame(app: &mut Desktop, ctx: &egui::Context, events: Vec<Event>) -> egui::FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1130.0, 770.0))),
            events,
            ..Default::default()
        },
        |ctx| app.draw(ctx),
    )
}

fn text_center(shape: &Shape, text: &str) -> Option<Pos2> {
    match shape {
        Shape::Text(shape) if shape.galley.text() == text => {
            Some(shape.pos + shape.galley.rect.center().to_vec2())
        }
        Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_center(shape, text)),
        _ => None,
    }
}

fn click(app: &mut Desktop, ctx: &egui::Context, text: &str) {
    let output = frame(app, ctx, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| text_center(&shape.shape, text))
        .unwrap_or_else(|| panic!("Cannot find visible control {text:?}"));
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(app, ctx, vec![Event::PointerMoved(pos), button(true)]);
    frame(app, ctx, vec![button(false)]);
}

async fn settle(app: &mut Desktop, ctx: &egui::Context) {
    for _ in 0..200 {
        frame(app, ctx, vec![]);
        if app.current_work.is_none() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("Operation still pending: {:?}", app.current_work);
}

#[tokio::test]
async fn dashboard_pairs_a_tv_and_controls_it_through_webos() -> Result<()> {
    let files = tempfile::tempdir()?;
    let config_file = files.path().join("config.json");
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    std::fs::write(&config_file, json!({"devices":[{
        "name":"desk", "address":"127.0.0.1", "port":listener.local_addr()?.port(), "plaintext":true
    }]}).to_string())?;
    let (observed, requests) = mpsc::channel();
    let server = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let observed = observed.clone();
            tokio::spawn(async move {
                let mut socket = accept_async(stream).await.unwrap();
                while let Some(Ok(message)) = socket.next().await {
                    let Message::Text(text) = message else {
                        continue;
                    };
                    let request: Value = serde_json::from_str(&text).unwrap();
                    let id = &request["id"];
                    let uri = request["uri"].as_str().unwrap_or_default();
                    let reply = if request["type"] == "register" {
                        json!({"id":id, "type":"registered", "payload":{"client-key":"desk-test"}})
                    } else {
                        observed.send(request.clone()).unwrap();
                        let payload = match uri {
                            "ssap://audio/getVolume" => {
                                json!({"volumeStatus":{"volume":24,"muteStatus":false}})
                            }
                            "ssap://com.webos.applicationManager/listLaunchPoints" => {
                                json!({"launchPoints":[{"id":"movie-app","title":"Movies"}]})
                            }
                            _ => json!({"state":"Active","returnValue":true}),
                        };
                        json!({"id":id,"type":"response","payload":payload})
                    };
                    if socket
                        .send(Message::Text(reply.to_string().into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            });
        }
    });
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut app = Desktop::new(
        config_file,
        files.path().join("state"),
        tokio::runtime::Handle::current(),
        &ctx,
    );
    click(&mut app, &ctx, "Pair TV");
    assert!(app.current_work.is_some());
    settle(&mut app, &ctx).await;
    assert_eq!(app.tv["desk"].power.as_deref(), Some("Active"));
    assert_eq!(app.tv["desk"].volume, Some(24));
    assert!(app.is_paired(&app.config.devices[0]));

    click(&mut app, &ctx, "Screen off");
    settle(&mut app, &ctx).await;
    assert_eq!(app.tv["desk"].power.as_deref(), Some("Screen Off"));

    click(&mut app, &ctx, "Mute");
    settle(&mut app, &ctx).await;
    assert_eq!(app.tv["desk"].mute, Some(true));

    click(&mut app, &ctx, "Open an app");
    settle(&mut app, &ctx).await;
    assert!(matches!(app.dialog, Some(Dialog::Apps { .. })));
    // A modal settles its centered size on the second frame.
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Movies");
    settle(&mut app, &ctx).await;
    server.abort();

    let mut seen = Vec::new();
    while let Ok(request) = requests.try_recv() {
        seen.push(request);
    }
    assert!(seen.iter().any(|request| request["uri"] == "ssap://com.webos.service.tvpower/power/turnOffScreen"));
    assert!(
        seen.iter()
            .any(|request| request["uri"] == "ssap://audio/setMute"
                && request["payload"]["mute"] == true)
    );
    assert!(
        seen.iter()
            .any(|request| request["uri"] == "ssap://system.launcher/launch"
                && request["payload"]["id"] == "movie-app")
    );
    Ok(())
}

#[tokio::test]
async fn desktop_creates_a_shared_config_and_detects_external_edits() -> Result<()> {
    let files = tempfile::tempdir()?;
    let config_file = files.path().join("config.json");
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut app = Desktop::new(
        config_file.clone(),
        files.path().join("state"),
        tokio::runtime::Handle::current(),
        &ctx,
    );
    click(&mut app, &ctx, "Add by IP");
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Living-room");
    frame(&mut app, &ctx, vec![Event::Text("office".to_owned())]);
    click(&mut app, &ctx, "192.168.1.50");
    frame(&mut app, &ctx, vec![Event::Text("192.0.2.3".to_owned())]);
    click(&mut app, &ctx, "Save");
    assert!(app.dialog.is_none(), "form error: {:?}", app.form_error);
    assert_eq!(Config::read(&config_file)?.devices[0].name, "office");

    let new_config = json!({"devices":[{"name":"other","address":"192.0.2.5"}]}).to_string();
    std::fs::write(&config_file, &new_config)?;
    assert!(
        app.persist(vec![], crate::config::Automation::default())
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&config_file)?, new_config);
    Ok(())
}
