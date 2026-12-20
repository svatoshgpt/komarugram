use gpui::{Context, IntoElement, Render, Window, div, prelude::*, rgb};
use komaru_desktop::capture::{self, Sample};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

pub struct MediaDiagnostics {
    path: PathBuf,
    sample: io::Result<Option<Sample>>,
}

impl MediaDiagnostics {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let capture_path = path.clone();
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let path = capture_path.clone();
                let sample = cx
                    .background_executor()
                    .spawn(async move { capture::read_latest(&path) })
                    .await;
                if view.update(cx, |data, cx| {
                    data.sample = sample;
                    cx.notify();
                }).is_err() {
                    break;
                }
            }
        }).detach();
        Self { path, sample: Ok(None) }
    }
}

impl Render for MediaDiagnostics {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_6()
            .bg(rgb(0x171b23))
            .text_color(rgb(0xe5ebf5))
            .child(div().text_xl().child("Media diagnostics"))
            .child(div().text_sm().text_color(rgb(0xa6b3c9)).child(self.path.display().to_string()));
        match &self.sample {
            Ok(Some(sample)) => {
                let age = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis()
                    .saturating_sub(u128::from(sample.unix_ms)) / 1000;
                let values = [
                    ("Video decoders", sample.video_decoders.to_string()),
                    ("GPU decoders", sample.gpu_decoders.to_string()),
                    ("GPU device leases", sample.gpu_device_leases.to_string()),
                    ("GPU frames held by the client", sample.gpu_frames_in_app.to_string()),
                    ("Decoder pools", sample.decoder_pools.to_string()),
                    ("Fixed pool slots", sample.fixed_pool_slots.to_string()),
                    ("Estimated GPU budget", format!("{:.1} MiB", sample.estimated_gpu_bytes as f64 / 1048576.0)),
                ];
                panel = panel.child(div().text_sm().child(format!("Last sample {age} s ago")));
                for (label, value) in values {
                    panel = panel.child(
                        div().flex().justify_between().gap_2().rounded_md().px_3().py_2()
                            .bg(rgb(0x222936)).child(label).child(value),
                    );
                }
            }
            Ok(None) => panel = panel.child("Waiting for the first capture sample."),
            Err(error) => panel = panel.child(error.to_string()),
        }
        panel
    }
}
