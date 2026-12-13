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
                                json!({"launchPoints":[
                                    {"id":"movie-app","title":"Movies"},
                                    {"id":"", "title":"Invalid"},
                                    {"id":"music","title":""},
                                    {"id":"second","title":"movies"},
                                    {"id":"audio"}
                                ]})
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
    let mut tv = TvState::default();
    tv.refresh(&status);
    assert_eq!((tv.volume, tv.mute), (Some(24), Some(false)));

    Work::Control(Command::ScreenOff)
        .run(device, &state)
        .await?;
    Work::Control(Command::Mute { mode: Switch::On })
        .run(device, &state)
        .await?;
    let payload = Work::Apps.run(device, &state).await?;
    let apps = installed_apps(&payload);
    let entries: Vec<_> = apps
        .iter()
        .map(|app| (app.id.as_str(), app.title.as_str()))
        .collect();
    assert_eq!(
        entries,
        [
            ("audio", "audio"),
            ("movie-app", "Movies"),
            ("second", "movies"),
            ("music", "music"),
        ]
    );
    let id = apps[1].id.clone();
    Work::Control(Command::Launch { id })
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
fn refresh_failure_clears_readings_but_preserves_pairing() {
    let mut tv = TvState::default();
    tv.sync_pairing(Ok(true));
    assert!(tv.needs_refresh());
    tv.refresh(&json!({"power":{"state":"Active"}, "audio":{"volume":42, "muted":true}}));
    tv.sync_pairing(Ok(true));
    assert!(tv.screen_on());
    assert_eq!((tv.volume, tv.mute), (Some(42), Some(true)));
    assert!(!tv.needs_refresh());

    tv.failed(&Work::Refresh, anyhow::anyhow!("offline"));
    assert!(tv.paired);
    assert!(!tv.needs_refresh());
    assert_eq!(tv.status(), "Status unavailable");
    assert_eq!((tv.volume, tv.mute), (None, None));
    assert_eq!(tv.error.as_deref(), Some("offline"));

    tv.sync_pairing(Ok(false));
    assert_eq!(tv.status(), "Not paired");
    assert!(tv.error.is_none());
}

#[test]
fn volume_steps_respect_unknown_levels_and_limits() {
    let mut tv = TvState::default();
    for (volume, down, up) in [
        (None, None, None),
        (Some(0), None, Some(5)),
        (Some(2), Some(0), Some(7)),
        (Some(98), Some(93), Some(100)),
        (Some(100), Some(95), None),
    ] {
        tv.volume = volume;
        assert_eq!((tv.volume_step(-5), tv.volume_step(5)), (down, up));
    }
}

#[test]
fn commands_update_only_the_affected_readings() {
    let mut tv = TvState::default();
    tv.sync_pairing(Ok(true));
    tv.controlled(Command::ScreenOff, &json!({}));
    tv.controlled(Command::Volume { level: Some(20) }, &json!({}));
    tv.controlled(Command::Mute { mode: Switch::On }, &json!({}));
    assert_eq!(tv.status(), "Screen off");
    assert_eq!((tv.volume, tv.mute), (Some(20), Some(true)));

    tv.controlled(
        Command::PowerOff,
        &json!({"skipped": "Already inactive", "state":"Active Standby"}),
    );
    assert_eq!(tv.status(), "Active Standby");
    assert_eq!(tv.notice.as_deref(), Some("Already inactive"));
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
