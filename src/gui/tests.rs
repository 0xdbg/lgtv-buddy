use super::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::sync::mpsc;
use tokio::net::TcpListener;
use tokio_tungstenite::{accept_async, tungstenite::Message};

#[tokio::test]
async fn gpui_actions_pair_and_control_a_webos_tv() -> Result<()> {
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
    let config = Config::read(&config_file)?;
    let device = &config.devices[0];
    let state = files.path().join("state");
    assert_eq!(Work::Pair.run(device, &state).await?["paired"], true);
    assert!(Client::is_paired(device, &state)?);
    let status = Work::Refresh.run(device, &state).await?;
    assert_eq!(status["power"]["state"], "Active");
    assert_eq!(audio_state(&status["audio"]), (Some(24), Some(false)));

    Work::Control(Command::ScreenOff, "Screen off")
        .run(device, &state)
        .await?;
    Work::Control(Command::Mute { mode: Switch::On }, "Muted")
        .run(device, &state)
        .await?;
    let payload = Work::Apps.run(device, &state).await?;
    let id = installed_apps(&payload).pop().unwrap().id;
    Work::Control(Command::Launch { id }, "App opened")
        .run(device, &state)
        .await?;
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

#[test]
fn editor_writes_cli_configuration_and_preserves_external_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.json");
    let mut file = ConfigFile::new(path.clone());
    let mut config = file.read()?;
    let draft = DeviceDraft {
        name: "office".into(),
        address: "192.0.2.3".into(),
        macs: "00:11:22:33:44:55, 66:77:88:99:aa:bb".into(),
        hdmi: Some(2),
        ..Default::default()
    };
    config.devices.push(draft.build()?);
    file.save(&config)?;
    let device = Config::read(&path)?.devices.remove(0);
    assert_eq!((device.name.as_str(), device.hdmi), ("office", Some(2)));
    assert_eq!(device.macs.len(), 2);

    let external = br#"{"devices":[]}"#;
    std::fs::write(&path, external)?;
    assert!(file.save(&config).is_err());
    assert_eq!(std::fs::read(path)?, external);
    Ok(())
}
