use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::Interface;

#[derive(Clone, Copy, Default)]
pub struct Memory {
    process: Option<(usize, usize, usize)>,
    gpu: Option<(u64, u64)>,
}

fn process() -> Option<(usize, usize, usize)> {
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size,
        ..Default::default()
    };
    unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::addr_of_mut!(counters).cast(),
            size,
        )
        .as_bool()
    }
    .then_some((
        counters.WorkingSetSize,
        counters.PeakWorkingSetSize,
        counters.PrivateUsage,
    ))
}

fn gpu() -> Option<(u64, u64)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut total = (0u64, 0u64);
        let mut found = false;
        for i in 0..32 {
            let adapter = match factory.EnumAdapters1(i) {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => return None,
            };
            if adapter.GetDesc1().ok()?.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let adapter: IDXGIAdapter3 = adapter.cast().ok()?;
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                .ok()?;
            total.0 = total.0.saturating_add(info.CurrentUsage);
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut info)
                .ok()?;
            total.1 = total.1.saturating_add(info.CurrentUsage);
            found = true;
        }
        found.then_some(total)
    }
}

impl Memory {
    pub fn sample() -> Self {
        Self {
            process: process(),
            gpu: gpu(),
        }
    }
    pub fn label(self, english: bool) -> String {
        let mut lines = Vec::new();
        if let Some((ram, peak, private)) = self.process {
            let (ram, peak, private) = (ram >> 20, peak >> 20, private >> 20);
            lines.push(if english {
                format!("Working set: {ram} MiB · Peak: {peak} MiB\nPrivate commit: {private} MiB")
            } else {
                format!("ОЗУ процесса: {ram} МиБ · Пик: {peak} МиБ\nЧастная память: {private} МиБ")
            });
        }
        if let Some((local, other)) = self.gpu {
            let (local, other) = (local >> 20, other >> 20);
            lines.push(if english {
                format!("GPU: {local} MiB local · {other} MiB non-local")
            } else {
                format!("GPU: {local} МиБ локально · {other} МиБ вне адаптера")
            });
        } else if self.process.is_some() {
            lines.push(
                if english {
                    "GPU usage unavailable"
                } else {
                    "Нет данных о памяти GPU"
                }
                .to_owned(),
            );
        }
        lines.join("\n")
    }
}
#[test]
fn process_memory_and_missing_gpu() {
    let (used, peak, private) = process().unwrap();
    assert!(used > 0 && peak >= used && private > 0);
    let memory = Memory {
        process: Some((used, peak, private)),
        gpu: None,
    };
    assert!(memory.label(true).contains("unavailable"));
    assert!(memory.label(false).contains("Нет данных"));
    assert!(Memory::sample().label(true).contains("Working set"));
}

#[derive(Default)]
pub struct PanelUsage {
    first: Option<Memory>,
    peak: Memory,
    tasks: usize,
    players: usize,
    after: Option<Memory>,
}

impl PanelUsage {
    pub fn record(&mut self, sample: Memory, tasks: usize, players: usize) {
        self.first.get_or_insert(sample);
        self.tasks = self.tasks.max(tasks);
        self.players = self.players.max(players);
        if let Some((ram, _, private)) = sample.process {
            let (r, _, p) = self.peak.process.unwrap_or_default();
            self.peak.process = Some((ram.max(r), 0, private.max(p)));
        }
        if let Some((local, other)) = sample.gpu {
            let (l, o) = self.peak.gpu.unwrap_or_default();
            self.peak.gpu = Some((local.max(l), other.max(o)));
        }
    }

    pub fn finish(&mut self, sample: Memory) {
        self.after = Some(sample);
    }

    pub fn label(&self, english: bool) -> String {
        let Some(first) = self.first else {
            return String::new();
        };
        let (tasks, players) = (self.tasks, self.players);
        let mut lines = vec![if english {
            format!(
                "GIF panel · Peak tasks: {tasks} · Players: {players}\nRAM / Private / GPU local / non-local (MiB)"
            )
        } else {
            format!(
                "Панель GIF · Пик задач: {tasks} · Плееров: {players}\nОЗУ / Частная / GPU локально / вне адаптера (МиБ)"
            )
        }];
        for (en, ru, sample) in [
            ("Open", "Открытие", Some(first)),
            ("Sampled peak", "Пик по замерам", Some(self.peak)),
            ("30 s after close", "Через 30 с после закрытия", self.after),
        ] {
            let Some(sample) = sample else { continue };
            let ram = sample
                .process
                .map(|(r, _, p)| format!("{} / {}", r >> 20, p >> 20))
                .unwrap_or_else(|| "— / —".into());
            let gpu = sample
                .gpu
                .map(|(l, o)| format!("{} / {}", l >> 20, o >> 20))
                .unwrap_or_else(|| "— / —".into());
            lines.push(format!("{}: {ram} / {gpu}", if english { en } else { ru }));
        }
        lines.join("\n")
    }
}

#[test]
fn panel_peaks_exclude_previous_activity_and_followup() {
    let mut panel = PanelUsage::default();
    assert!(panel.label(true).is_empty());
    let first = Memory {
        process: Some((20 << 20, 900 << 20, 7 << 20)),
        gpu: None,
    };
    panel.record(first, 3, 0);
    panel.record(
        Memory {
            process: Some((40 << 20, 900 << 20, 6 << 20)),
            gpu: Some((12 << 20, 4 << 20)),
        },
        1,
        2,
    );
    panel.finish(Memory {
        process: Some((50 << 20, 900 << 20, 10 << 20)),
        gpu: None,
    });
    let label = panel.label(true);
    assert!(label.contains("Peak tasks: 3 · Players: 2"));
    assert!(label.contains("Sampled peak: 40 / 7 / 12 / 4"));
    assert!(label.contains("30 s after close: 50 / 10 / — / —"));
    assert!(!label.contains("900"));
    assert!(panel.label(false).contains("Открытие: 20 / 7"));
}
