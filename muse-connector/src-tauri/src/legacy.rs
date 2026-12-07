//! 旧系统迁移事务：先停看门狗，按原 Enabled/Running 快照恢复。
use crate::profile::RuntimeProfile;
use serde::{Deserialize, Serialize};
use serde_json::Value;
const API: &str = "MuseFileBridge API";
const TUNNEL: &str = "MuseFileBridge Tunnel";
const WATCHDOG: &str = "MuseFileBridge Watchdog";
const TASKS: [&str; 3] = [WATCHDOG, API, TUNNEL];
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub name: String,
    pub exists: bool,
    pub enabled: bool,
    pub running: bool,
    #[serde(default)]
    pub xml: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct TaskInfo {
    pub name: String,
    pub exists: bool,
    pub enabled: bool,
    pub running: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct LegacyState {
    pub tasks: Vec<TaskInfo>,
    pub port_occupied: bool,
    pub needs_takeover: bool,
    pub can_restore: bool,
    pub migration_phase: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationRecord {
    pub schema_version: u32,
    pub phase: String,
    pub created_at: String,
    pub tasks: Vec<TaskRecord>,
    pub prior_funnel: Option<Value>,
}
trait TaskOps {
    fn read(&self) -> Result<Vec<TaskRecord>, String>;
    fn change(&self, name: &str, action: &str) -> Result<(), String>;
}
struct WindowsTasks;
impl TaskOps for WindowsTasks {
    fn read(&self) -> Result<Vec<TaskRecord>, String> {
        let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);$ErrorActionPreference='Stop';$items=@();foreach($name in @('MuseFileBridge Watchdog','MuseFileBridge API','MuseFileBridge Tunnel')){$t=Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue;if($null -eq $t){$items+=@{name=$name;exists=$false;enabled=$false;running=$false;xml=''}}else{$items+=@{name=$name;exists=$true;enabled=[bool]$t.Settings.Enabled;running=($t.State.ToString() -eq 'Running');xml=(Export-ScheduledTask -TaskName $name)}}};ConvertTo-Json -InputObject $items -Depth 8 -Compress"#;
        let mut cmd = std::process::Command::new("powershell.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let output = cmd
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .map_err(|_| {
                crate::profile::msg(
                    "无法读取旧计划任务",
                    "Could not read the legacy scheduled task",
                    "旧スケジュールタスクを読み取れませんでした",
                    "이전 예약 작업을 읽지 못했습니다",
                )
            })?;
        if !output.status.success() {
            return Err(crate::profile::msg(
                "旧任务读取失败，请检查任务计划程序权限",
                "Reading the legacy task failed; check the Task Scheduler permissions",
                "旧タスクの読み取りに失敗しました。タスクスケジューラの権限を確認してください",
                "이전 작업을 읽지 못했습니다. 작업 스케줄러 권한을 확인하세요",
            ));
        }
        serde_json::from_slice(&output.stdout).map_err(|_| {
            crate::profile::msg(
                "旧任务状态解析失败",
                "Failed to parse the legacy task state",
                "旧タスクの状態解析に失敗しました",
                "이전 작업 상태를 구문 분석하지 못했습니다",
            )
        })
    }
    fn change(&self, name: &str, action: &str) -> Result<(), String> {
        if !TASKS.contains(&name) {
            return Err(crate::profile::msg(
                "迁移记录包含未知任务，已拒绝操作",
                "The migration record contains an unknown task; the operation was refused",
                "移行記録に不明なタスクが含まれているため、操作を拒否しました",
                "마이그레이션 기록에 알 수 없는 작업이 포함되어 작업을 거부했습니다",
            ));
        }
        let mut cmd = std::process::Command::new("schtasks.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        match action {
            "disable" => {
                cmd.args(["/Change", "/TN", name, "/DISABLE"]);
            }
            "enable" => {
                cmd.args(["/Change", "/TN", name, "/ENABLE"]);
            }
            "end" => {
                cmd.args(["/End", "/TN", name]);
            }
            "run" => {
                cmd.args(["/Run", "/TN", name]);
            }
            _ => {
                return Err(crate::profile::msg(
                    "未知任务操作",
                    "Unknown task operation",
                    "不明なタスク操作です",
                    "알 수 없는 작업 동작입니다",
                ));
            }
        };
        let output = cmd.output().map_err(|_| {
            crate::profile::msg(
                "无法调用任务计划程序",
                "Could not invoke the Task Scheduler",
                "タスクスケジューラを呼び出せませんでした",
                "작업 스케줄러를 호출하지 못했습니다",
            )
        })?;
        if output.status.success() {
            Ok(())
        } else {
            Err(crate::profile::msgf(
                "{}：{} 失败，请检查是否需要管理员权限",
                "{}: {} failed; check whether administrator rights are required",
                "{}: {} に失敗しました。管理者権限が必要か確認してください",
                "{}: {}에 실패했습니다. 관리자 권한이 필요한지 확인하세요",
                &[&name, &action],
            ))
        }
    }
}
fn public_tasks(tasks: Vec<TaskRecord>) -> Vec<TaskInfo> {
    tasks
        .into_iter()
        .map(|t| TaskInfo {
            name: t.name,
            exists: t.exists,
            enabled: t.enabled,
            running: t.running,
        })
        .collect()
}
pub fn check_legacy(profile: &RuntimeProfile) -> Result<LegacyState, String> {
    let tasks = WindowsTasks.read()?;
    let port_occupied = std::net::TcpStream::connect_timeout(
        &"127.0.0.1:18790".parse().unwrap(),
        std::time::Duration::from_millis(250),
    )
    .is_ok();
    let record = read_record(profile).ok();
    Ok(LegacyState {
        needs_takeover: tasks.iter().any(|t| t.exists),
        tasks: public_tasks(tasks),
        port_occupied,
        can_restore: record.as_ref().is_some_and(|r| r.phase != "restored"),
        migration_phase: record.map(|r| r.phase),
    })
}
fn record_path(profile: &RuntimeProfile) -> std::path::PathBuf {
    profile.home.join("migration-state.json")
}
fn save_record(profile: &RuntimeProfile, record: &MigrationRecord) -> Result<(), String> {
    crate::core::storage::atomic_write(
        &record_path(profile),
        &serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?,
    )
    .map_err(|_| {
        crate::profile::msg(
            "无法保存迁移事务，已停止后续操作",
            "Could not save the migration transaction; further operations were stopped",
            "移行トランザクションを保存できなかったため、後続の処理を停止しました",
            "마이그레이션 트랜잭션을 저장하지 못해 후속 작업을 중단했습니다",
        )
    })
}
fn read_record(profile: &RuntimeProfile) -> Result<MigrationRecord, String> {
    let record: MigrationRecord =
        serde_json::from_slice(&std::fs::read(record_path(profile)).map_err(|_| {
            crate::profile::msg(
                "没有可恢复的迁移快照",
                "There is no migration snapshot to restore",
                "復元可能な移行スナップショットがありません",
                "복원할 수 있는 마이그레이션 스냅샷이 없습니다",
            )
        })?)
        .map_err(|_| {
            crate::profile::msg(
                "迁移快照损坏",
                "The migration snapshot is corrupted",
                "移行スナップショットが破損しています",
                "마이그레이션 스냅샷이 손상되었습니다",
            )
        })?;
    if record.schema_version != 1
        || record.tasks.len() != 3
        || TASKS
            .iter()
            .any(|name| record.tasks.iter().filter(|t| t.name == *name).count() != 1)
    {
        return Err(crate::profile::msg(
            "迁移快照格式无效",
            "The migration snapshot format is invalid",
            "移行スナップショットの形式が無効です",
            "마이그레이션 스냅샷 형식이 올바르지 않습니다",
        ));
    }
    Ok(record)
}
fn stop_tasks(ops: &impl TaskOps, tasks: &[TaskRecord]) -> Result<(), String> {
    for name in TASKS {
        if !tasks.iter().any(|t| t.name == name && t.exists) {
            continue;
        }
        let before = ops.read()?;
        if before.iter().any(|t| t.name == name && t.enabled) {
            ops.change(name, "disable")?;
        }
        let current = ops.read()?;
        let state = current
            .iter()
            .find(|t| t.name == name)
            .ok_or(crate::profile::msg(
                "旧任务消失，迁移已停止",
                "The legacy task disappeared; the migration was stopped",
                "旧タスクが見つからなくなったため、移行を停止しました",
                "이전 작업이 사라져 마이그레이션을 중단했습니다",
            ))?;
        if state.enabled {
            return Err(crate::profile::msgf(
                "{} 未实际禁用",
                "{} was not actually disabled",
                "{} は実際に無効化されていません",
                "{}이(가) 실제로 비활성화되지 않았습니다",
                &[&name],
            ));
        }
        if state.running {
            ops.change(name, "end")?;
        }
        let verified = ops.read()?;
        if verified
            .iter()
            .any(|t| t.name == name && (t.enabled || t.running))
        {
            return Err(crate::profile::msgf(
                "{} 仍在运行或未禁用",
                "{} is still running or not disabled",
                "{} はまだ実行中または無効化されていません",
                "{}이(가) 아직 실행 중이거나 비활성화되지 않았습니다",
                &[&name],
            ));
        }
    }
    Ok(())
}
fn restore_tasks(ops: &impl TaskOps, tasks: &[TaskRecord]) -> Result<(), String> {
    for name in [API, TUNNEL, WATCHDOG] {
        let Some(original) = tasks.iter().find(|t| t.name == name && t.exists) else {
            continue;
        };
        let current = ops.read()?;
        let state =
            current
                .iter()
                .find(|t| t.name == name && t.exists)
                .ok_or(crate::profile::msg(
                    "旧任务已不存在，不能按快照恢复",
                    "The legacy task no longer exists; it cannot be restored from the snapshot",
                    "旧タスクが存在しないため、スナップショットから復元できません",
                    "이전 작업이 더 이상 존재하지 않아 스냅샷에서 복원할 수 없습니다",
                ))?;
        if !original.running && state.running {
            ops.change(name, "end")?;
        }
        let must_enable = original.enabled || (original.running && !state.running);
        if state.enabled != must_enable {
            ops.change(name, if must_enable { "enable" } else { "disable" })?;
        }
        if original.running && !state.running {
            ops.change(name, "run")?;
        }
        if !original.enabled && must_enable {
            ops.change(name, "disable")?;
        }
        let verified = ops.read()?;
        let restored = verified
            .iter()
            .find(|t| t.name == name)
            .ok_or(crate::profile::msg(
                "恢复验证时任务消失",
                "The task disappeared during restore verification",
                "復元検証中にタスクが消失しました",
                "복원 검증 중 작업이 사라졌습니다",
            ))?;
        if restored.enabled != original.enabled || restored.running != original.running {
            return Err(crate::profile::msgf(
                "{} 未恢复到原状态",
                "{} was not restored to its original state",
                "{} が元の状態に復元されませんでした",
                "{}이(가) 원래 상태로 복원되지 않았습니다",
                &[&name],
            ));
        }
    }
    Ok(())
}
pub fn takeover(profile: &RuntimeProfile, prior_funnel: Option<Value>) -> Result<(), String> {
    profile.require_production()?;
    if let Ok(existing) = read_record(profile)
        && existing.phase != "restored"
        && existing.phase != "rolled_back"
    {
        return Err(crate::profile::msg(
            "已有未结束的迁移事务，请先恢复旧版",
            "An unfinished migration transaction exists; restore the legacy version first",
            "未完了の移行トランザクションがあります。先に旧版を復元してください",
            "완료되지 않은 마이그레이션 트랜잭션이 있습니다. 먼저 이전 버전을 복원하세요",
        ));
    }
    let tasks = WindowsTasks.read()?;
    if !tasks.iter().any(|t| t.exists) {
        return Err(crate::profile::msg(
            "没有发现旧计划任务，无需接管",
            "No legacy scheduled task was found; no takeover is needed",
            "旧スケジュールタスクは見つかりませんでした。引き継ぎは不要です",
            "이전 예약 작업이 발견되지 않아 인계가 필요하지 않습니다",
        ));
    }
    let mut record = MigrationRecord {
        schema_version: 1,
        phase: "stopping_legacy".into(),
        created_at: crate::core::audit::now_iso(),
        tasks,
        prior_funnel,
    };
    save_record(profile, &record)?;
    if let Err(error) = stop_tasks(&WindowsTasks, &record.tasks) {
        let restored = restore_tasks(&WindowsTasks, &record.tasks);
        record.phase = if restored.is_ok() {
            "rolled_back"
        } else {
            "recovery_required"
        }
        .into();
        save_record(profile, &record)?;
        return Err(crate::profile::msgf(
            "接管失败：{}；{}",
            "Takeover failed: {}; {}",
            "引き継ぎに失敗しました: {}。{}",
            "인계에 실패했습니다: {}; {}",
            &[
                &error,
                &if restored.is_ok() {
                    crate::profile::msg(
                        "旧任务状态已恢复",
                        "The legacy task state was restored",
                        "旧タスクの状態を復元しました",
                        "이전 작업 상태를 복원했습니다",
                    )
                } else {
                    crate::profile::msg(
                        "恢复不完整，请查看旧任务状态",
                        "The restore is incomplete; check the legacy task state",
                        "復元が不完全です。旧タスクの状態を確認してください",
                        "복원이 완료되지 않았습니다. 이전 작업 상태를 확인하세요",
                    )
                },
            ],
        ));
    }
    record.phase = "legacy_stopped".into();
    save_record(profile, &record)
}
pub fn mark_active(profile: &RuntimeProfile) -> Result<(), String> {
    let mut record = read_record(profile)?;
    record.phase = "active".into();
    save_record(profile, &record)
}
pub fn restore(profile: &RuntimeProfile) -> Result<MigrationRecord, String> {
    profile.require_production()?;
    let mut record = read_record(profile)?;
    record.phase = "restoring".into();
    save_record(profile, &record)?;
    if let Err(e) = restore_tasks(&WindowsTasks, &record.tasks) {
        record.phase = "recovery_required".into();
        save_record(profile, &record)?;
        return Err(e);
    }
    Ok(record)
}
pub fn mark_restored(profile: &RuntimeProfile) -> Result<(), String> {
    let mut record = read_record(profile)?;
    record.phase = "restored".into();
    save_record(profile, &record)
}
pub async fn restore_funnel(record: &MigrationRecord) -> Result<(), String> {
    let Some(cfg) = &record.prior_funnel else {
        return Ok(());
    };
    let Some(web) = cfg["Web"].as_object() else {
        return Ok(());
    };
    for (host, entry) in web {
        if cfg["AllowFunnel"][host] != true {
            continue;
        }
        let handlers = entry["Handlers"].as_object().ok_or(crate::profile::msg(
            "原隧道快照无效",
            "The original tunnel snapshot is invalid",
            "元のトンネルスナップショットが無効です",
            "원래 터널 스냅샷이 올바르지 않습니다",
        ))?;
        if handlers.len() != 1 || !handlers.contains_key("/") {
            return Err(crate::profile::msg(
                "原转发包含复杂路径，请按快照人工恢复",
                "The original forwarding contains complex paths; restore it manually from the snapshot",
                "元の転送設定に複雑なパスが含まれています。スナップショットに従って手動で復元してください",
                "원래 전달 구성에 복잡한 경로가 포함되어 있습니다. 스냅샷에 따라 수동으로 복원하세요",
            ));
        }
        let target = handlers["/"]["Proxy"]
            .as_str()
            .and_then(|s| s.strip_prefix("http://127.0.0.1:"))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(crate::profile::msg("原转发不是本机文件服务，已拒绝自动覆盖", "The original forwarding is not this device's file service; automatic overwrite was refused", "元の転送先はこの端末のファイルサービスではないため、自動上書きを拒否しました", "원래 전달 대상이 이 기기의 파일 서비스가 아니므로 자동 덮어쓰기를 거부했습니다"))?;
        if !host.ends_with(":443") {
            return Err(crate::profile::msg(
                "原转发端口不是 443，请人工恢复",
                "The original forwarding port is not 443; restore it manually",
                "元の転送ポートが 443 ではないため、手動で復元してください",
                "원래 전달 포트가 443이 아니므로 수동으로 복원하세요",
            ));
        }
        let exe =
            crate::tunnel::discover_executable("tailscale.exe").ok_or(crate::profile::msg(
                "无法找到 Tailscale 恢复原入口",
                "Could not find Tailscale to restore the original entry",
                "元のエントリを復元するための Tailscale が見つかりませんでした",
                "원래 진입점을 복원할 Tailscale을 찾을 수 없습니다",
            ))?;
        let current: Value = serde_json::from_str(
            &crate::tunnel::run_cli(&exe, &["funnel", "status", "--json"]).await?,
        )
        .map_err(|_| {
            crate::profile::msg(
                "无法确认当前入口",
                "Could not confirm the current entry",
                "現在のエントリを確認できませんでした",
                "현재 진입점을 확인하지 못했습니다",
            )
        })?;
        crate::tunnel::ensure_exclusive_mapping(&current, target, 443)?;
        crate::tunnel::run_cli(
            &exe,
            &["funnel", "--bg", "--https=443", &target.to_string()],
        )
        .await?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    struct Mock {
        tasks: Mutex<Vec<TaskRecord>>,
        actions: Mutex<Vec<String>>,
        fail: Option<String>,
    }
    impl TaskOps for Mock {
        fn read(&self) -> Result<Vec<TaskRecord>, String> {
            Ok(self.tasks.lock().unwrap().clone())
        }
        fn change(&self, name: &str, action: &str) -> Result<(), String> {
            self.actions
                .lock()
                .unwrap()
                .push(format!("{name}:{action}"));
            if self.fail.as_deref() == Some(&format!("{name}:{action}")) {
                return Err("模拟失败".into());
            }
            let mut tasks = self.tasks.lock().unwrap();
            let t = tasks.iter_mut().find(|t| t.name == name).unwrap();
            match action {
                "disable" => t.enabled = false,
                "enable" => t.enabled = true,
                "run" => t.running = true,
                "end" => t.running = false,
                _ => {}
            };
            Ok(())
        }
    }
    fn original() -> Vec<TaskRecord> {
        TASKS
            .iter()
            .map(|name| TaskRecord {
                name: (*name).into(),
                exists: true,
                enabled: *name != TUNNEL,
                running: *name == API,
                xml: String::new(),
            })
            .collect()
    }
    #[test]
    fn takeover_stops_watchdog_first_and_restore_preserves_disabled_tunnel() {
        let original = original();
        let mock = Mock {
            tasks: Mutex::new(original.clone()),
            actions: Mutex::new(vec![]),
            fail: None,
        };
        stop_tasks(&mock, &original).unwrap();
        let actions = mock.actions.lock().unwrap().clone();
        assert_eq!(actions[0], format!("{WATCHDOG}:disable"));
        restore_tasks(&mock, &original).unwrap();
        let tasks = mock.read().unwrap();
        assert!(!tasks.iter().find(|t| t.name == TUNNEL).unwrap().enabled);
        assert!(tasks.iter().find(|t| t.name == API).unwrap().running);
    }
    #[test]
    fn failed_disable_does_not_continue_to_stop_api() {
        let original = original();
        let mock = Mock {
            tasks: Mutex::new(original.clone()),
            actions: Mutex::new(vec![]),
            fail: Some(format!("{WATCHDOG}:disable")),
        };
        assert!(stop_tasks(&mock, &original).is_err());
        assert!(
            mock.actions
                .lock()
                .unwrap()
                .iter()
                .all(|s| !s.starts_with(API))
        );
    }
    #[test]
    fn already_disabled_tasks_need_no_write_permission_to_take_over_or_restore() {
        let original: Vec<_> = original()
            .into_iter()
            .map(|mut t| {
                t.enabled = false;
                t.running = false;
                t
            })
            .collect();
        let mock = Mock {
            tasks: Mutex::new(original.clone()),
            actions: Mutex::new(vec![]),
            fail: None,
        };
        stop_tasks(&mock, &original).unwrap();
        restore_tasks(&mock, &original).unwrap();
        assert!(mock.actions.lock().unwrap().is_empty());
    }
}
