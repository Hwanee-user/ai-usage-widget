use crate::api::{parse_iso8601, FetchError, Limit, Usage};
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Reading {
    pub usage: Usage,
    pub details: Vec<String>,
    pub as_of: Option<i64>,
    pub group: Option<String>,
    pub groups: Vec<String>,
}

const TAIL_BYTES: u64 = 512 * 1024;

fn user_path(relative: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(relative))
}

fn codex_sessions() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| user_path(".codex"));
    Some(home?.join("sessions"))
}

fn any_codex_rollout(sessions: PathBuf, mut visit: impl FnMut(fs::DirEntry) -> bool) -> bool {
    let mut dirs = vec![sessions];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if kind.is_file() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("rollout-") && name.ends_with(".jsonl") && visit(entry) {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn codex_has_history() -> bool {
    codex_sessions().is_some_and(|sessions| any_codex_rollout(sessions, |_| true))
}

pub(crate) fn codex() -> Result<Reading, FetchError> {
    let mut files = Vec::new();
    let mut has_history = false;
    if let Some(sessions) = codex_sessions() {
        any_codex_rollout(sessions, |entry| {
            has_history = true;
            if let Ok(time) = entry.metadata().and_then(|m| m.modified()) {
                files.push((time, entry.path()));
            }
            false
        });
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    files.iter().take(5).find_map(|(_, path)| read_tail(path).ok().flatten())
        .ok_or_else(|| {
            if has_history {
                FetchError::Other("codex 사용량 기록을 읽을 수 없습니다".into())
            } else {
                FetchError::NotSetUp("codex 사용 기록이 없습니다".into())
            }
        })
}

fn read_tail(path: &Path) -> std::io::Result<Option<Reading>> {
    let mut file = fs::File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(parse_codex_tail(&bytes, start != 0))
}

fn parse_codex_tail(bytes: &[u8], clipped: bool) -> Option<Reading> {
    let bytes = if clipped {
        &bytes[bytes.iter().position(|&b| b == b'\n')? + 1..]
    } else {
        bytes
    };
    bytes.rsplit(|&b| b == b'\n').find_map(|line| {
        if !line.windows(b"\"rate_limits\"".len()).any(|w| w == b"\"rate_limits\"") {
            return None;
        }
        let value: Value = serde_json::from_slice(line).ok()?;
        let limits = value["payload"]["rate_limits"].as_object()?;
        let mut reading = Reading {
            as_of: Some(parse_iso8601(value["timestamp"].as_str()?)?),
            ..Reading::default()
        };
        for window in ["primary", "secondary"].into_iter().filter_map(|key| limits.get(key)) {
            let Some(minutes) = window["window_minutes"].as_u64() else { continue };
            let limit = window["used_percent"].as_f64().map(|percent| Limit {
                percent,
                resets_at: window["resets_at"].as_i64(),
            });
            if minutes <= 1440 {
                reading.usage.has_five_hour = true;
                reading.usage.five_hour = limit;
            } else {
                reading.usage.weekly = limit;
            }
        }
        if let Some(credits) = limits.get("credits").filter(|v| v.is_object()) {
            let has = if credits["has_credits"].as_bool() == Some(true) { "있음" } else { "없음" };
            let balance = &credits["balance"];
            let balance = balance.as_str().map(str::to_owned).unwrap_or_else(|| balance.to_string());
            reading.details.push(format!("크레딧: {has}, 잔액 {balance}"));
        }
        reading.details.push("codex 마지막 사용 시점 기준(로컬 기록, 실시간 아님)".into());
        Some(reading)
    })
}

pub(crate) fn find_agy(path: Option<&Path>) -> Option<PathBuf> {
    let default = user_path(".gemini\\bin\\agy.exe");
    path.or(default.as_deref())
        .and_then(|p| fs::canonicalize(p).ok().filter(|p| p.is_file()))
        .or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .filter(|dir| dir.is_absolute())
                .find_map(|p| fs::canonicalize(p.join("agy.exe")).ok().filter(|p| p.is_file()))
        })
}

pub(crate) fn agy(path: Option<&Path>, group: Option<&str>) -> Result<Reading, FetchError> {
    let exe = find_agy(path)
        .ok_or_else(|| FetchError::NotSetUp("agy를 찾을 수 없습니다".into()))?;
    let work = PathBuf::from(std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| FetchError::Other("LOCALAPPDATA를 확인할 수 없습니다".into()))?)
        .join("AiUsageWidgetRs\\agy-empty");
    let io_error = |e: std::io::Error| FetchError::Other(format!("agy 오류: {e}"));
    fs::create_dir_all(&work).map_err(io_error)?;
    let mut child = Command::new(exe)
        .args(["usage", "--json"])
        .creation_flags(0x08000000)
        .current_dir(work)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn().map_err(io_error)?;
    let deadline = Instant::now() + Duration::from_secs(60);
    fn drain(mut pipe: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = tx.send(pipe.read_to_end(&mut bytes).map(|_| bytes));
        });
        rx
    }
    let stdout = drain(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let timeout = || FetchError::Other("agy 실행 시간이 60초를 초과했습니다".into());
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result.err().map_or_else(timeout, io_error));
            }
        }
    };
    let output_deadline = deadline.max(Instant::now() + Duration::from_secs(5));
    let output_timeout = || FetchError::Other("agy 출력을 기다리는 시간이 초과되었습니다".into());
    let out = stdout.recv_timeout(output_deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| output_timeout())?.map_err(io_error)?;
    stderr.recv_timeout(output_deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| output_timeout())?.map_err(io_error)?;
    if status.success() {
        if let Some(reading) = parse_agy(&out, group) {
            return Ok(reading);
        }
    }
    let snippet: String = String::from_utf8_lossy(&out).chars()
        .filter(|c| !matches!(c, '\r' | '\n')).take(200).collect();
    Err(FetchError::Other(format!("agy 사용량을 가져오지 못했습니다: {snippet}")))
}

fn parse_agy(bytes: &[u8], group: Option<&str>) -> Option<Reading> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value["status"].as_str() != Some("SUCCESS") {
        return None;
    }
    let groups: Vec<_> = value["command"]["data"]["groups"].as_array()?.iter()
        .filter_map(|g| Some((g["name"].as_str()?, &g["buckets"]))).collect();
    let selected = groups.iter().position(|(name, _)| Some(*name) == group)
        .or_else(|| groups.iter().position(|(name, _)| name.contains("Gemini")))
        .unwrap_or(0);
    let &(name, _) = groups.get(selected)?;
    let mut reading = Reading {
        group: Some(name.into()),
        groups: groups.iter().map(|(name, _)| (*name).into()).collect(),
        ..Reading::default()
    };
    for (i, (name, buckets)) in groups.into_iter().enumerate() {
        let mut usage = Usage::default();
        for bucket in buckets.as_array().into_iter().flatten() {
            let limit = bucket["remaining_fraction"].as_f64()
                .filter(|f| (0.0..=1.0).contains(f))
                .map(|remaining| Limit {
                    percent: (1.0 - remaining) * 100.0,
                    resets_at: bucket["reset_time"].as_str().and_then(parse_iso8601),
                });
            match bucket["window"].as_str() {
                Some("5h") => {
                    usage.has_five_hour = true;
                    usage.five_hour = limit;
                }
                Some("weekly") => usage.weekly = limit,
                _ => {}
            }
        }
        if i == selected {
            reading.usage = usage;
        } else {
            let percent = |l: Option<Limit>| l.map_or("–".into(), |l| format!("{:.0}%", l.percent));
            reading.details.push(format!("{name}: 5시간 {} · 주간 {}", percent(usage.five_hour), percent(usage.weekly)));
        }
    }
    Some(reading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_local_tools_without_reading_or_running_them() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("ai-usage-{}-{stamp}", std::process::id()));
        let sessions = dir.join("sessions");
        let nested = sessions.join("2026");
        std::fs::create_dir_all(nested.join("rollout-directory.jsonl")).unwrap();
        std::fs::write(nested.join("unrelated.jsonl"), []).unwrap();
        let before = super::any_codex_rollout(sessions.clone(), |_| true);
        std::fs::write(nested.join("rollout-example.jsonl"), []).unwrap();
        let after = super::any_codex_rollout(sessions, |_| true);

        let exe = dir.join("agy.exe");
        std::fs::write(&exe, []).unwrap();
        let expected_exe = std::fs::canonicalize(&exe).unwrap();
        let found_exe = super::find_agy(Some(&exe));

        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!before);
        assert!(after);
        assert_eq!(found_exe, Some(expected_exe));
    }

    #[test]
    fn codex_latest_sample() {
        let bytes = include_bytes!("../samples/codex-rollout.jsonl");
        let reading = parse_codex_tail(bytes, false).unwrap();
        assert_eq!(reading.usage.five_hour.unwrap().percent, 2.0);
        assert_eq!(reading.usage.weekly.unwrap().percent, 17.0);
        assert_eq!(reading.as_of, Some(1797856510));
        assert_eq!(reading.details[0], "크레딧: 없음, 잔액 0");
    }

    #[test]
    fn codex_ignores_clipped_and_invalid_lines_and_classifies_by_minutes() {
        let bytes = br#"{"timestamp":"2026-12-21T12:35:10Z","payload":{"rate_limits":{"primary":{"used_percent":99,"window_minutes":300}}}}
{"timestamp":"2026-12-21T12:34:00Z","payload":{"rate_limits":{"primary":{"used_percent":17,"window_minutes":1441},"secondary":{"used_percent":2,"window_minutes":1440}}}}
{"rate_limits":
"#;
        let reading = parse_codex_tail(bytes, true).unwrap();
        assert!(reading.usage.has_five_hour);
        assert_eq!(reading.usage.five_hour.unwrap().percent, 2.0);
        assert_eq!(reading.usage.weekly.unwrap().percent, 17.0);
        assert!(parse_codex_tail(b"clipped without newline", true).is_none());
    }

    #[test]
    fn agy_sample_and_group_selection() {
        let bytes = include_bytes!("../samples/agy-usage.json");
        let reading = parse_agy(bytes, Some("unknown")).unwrap();
        assert_eq!(reading.group.as_deref(), Some("Gemini Models"));
        assert_eq!(reading.usage.five_hour.unwrap().percent, 0.0);
        assert!((reading.usage.weekly.unwrap().percent - 16.6).abs() < 0.01);
        assert_eq!(reading.details, ["Claude and GPT models: 5시간 0% · 주간 0%"]);

        let reading = parse_agy(bytes, Some("Claude and GPT models")).unwrap();
        assert_eq!(reading.group.as_deref(), Some("Claude and GPT models"));
        assert_eq!(reading.usage.weekly.unwrap().resets_at, None);

        let bytes = String::from_utf8_lossy(bytes).replace("Gemini Models", "Other models");
        let reading = parse_agy(bytes.as_bytes(), None).unwrap();
        assert_eq!(reading.group.as_deref(), Some("Other models"));
    }
}
