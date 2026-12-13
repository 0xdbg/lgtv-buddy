use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path == "images/tv.svg" {
            return Ok(Some(Cow::Borrowed(include_bytes!("tv.svg"))));
        }

        let strokes = match path {
            "buddy" => {
                "M5 4h14q3 0 3 3v9q0 3-3 3H5q-3 0-3-3V7q0-3 3-3ZM8 10v1m8-1v1m-6 2q2 2 4 0M9 22h6"
            }
            "tv" => "M4 4h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM8 21h8",
            "plus" => "M5 12h14M12 5v14",
            "minus" => "M5 12h14",
            "discover" => {
                "M3 9V5q0-2 2-2h4m6 0h4q2 0 2 2v4m0 6v4q0 2-2 2h-4m-6 0H5q-2 0-2-2v-4m5-3a4 4 0 1 0 8 0 4 4 0 1 0-8 0"
            }
            "settings" => {
                "M3 7h3m6 0h9M3 17h9m6 0h3M6 7a3 3 0 1 0 6 0 3 3 0 1 0-6 0m6 10a3 3 0 1 0 6 0 3 3 0 1 0-6 0"
            }
            "refresh" => "M3 10a9 9 0 0 1 16-4l2 3m0-6v6h-6m6 5a9 9 0 0 1-16 4l-2-3m0 6v-6h6",
            "edit" => "M4 15 16 3q1-1 2 0l3 3q1 1 0 2L9 20l-6 1zM14 5l5 5",
            "power" => "M12 2v10M6.5 5.5a9 9 0 1 0 11 0",
            "hdmi" => "M3 6h18v8l-4 4H7l-4-4zM7 10v2m3-2v2m4-2v2m3-2v2",
            "volume" => "M3 9h4l5-4v14l-5-4H3zM16 9q3 3 0 6m3-9q6 6 0 12",
            "muted" => "M3 9h4l5-4v14l-5-4H3zM16 10l5 5m0-5-5 5",
            "remote" => {
                "M9 2h6q3 0 3 3v14q0 3-3 3H9q-3 0-3-3V5q0-3 3-3ZM10 8a2 2 0 1 0 4 0 2 2 0 1 0-4 0m0 6h.1m3.9 0h.1M10 17h.1m3.9 0h.1"
            }
            "back" => "M10 5 3 12l7 7M3 12h12q6 0 6 6",
            "home" => "M3 10l9-8 9 8v11h-6v-7H9v7H3z",
            "apps" => "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
            "up" => "m6 15 6-6 6 6",
            "down" => "m6 9 6 6 6-6",
            "left" => "m15 6-6 6 6 6",
            "right" => "m9 6 6 6-6 6",
            _ => return Ok(None),
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{strokes}"/></svg>"#
        );
        Ok(Some(Cow::Owned(svg.into_bytes())))
    }

    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
