use serde::{Deserialize, Serialize};
use serde_json::ser::{PrettyFormatter, Serializer};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

// 工作区面板类型，序列化为小写字符串。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelType {
    Terminal,
    Monitor,
}

fn default_refresh_ms() -> u64 {
    2000
}

// 工作区内的单个面板配置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelConfig {
    pub id: String,
    #[serde(rename = "type")]
    pub panel_type: PanelType,
    pub title: String,
    pub ratio: f64,
    #[serde(default)]
    pub startup_dir: String,
    #[serde(default)]
    pub startup_cmd: String,
    #[serde(default = "default_refresh_ms")]
    pub refresh_interval_ms: u64,
}

// 单个运维工作区配置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    pub host_alias: String,
    #[serde(default)]
    pub last_used_at: u64,
    pub panels: Vec<PanelConfig>,
}

// 按传入 ID 顺序重排工作区，未列出的已有工作区按原相对顺序附在末尾。
fn apply_workspace_order(
    workspaces: Vec<WorkspaceConfig>,
    workspace_ids: &[String],
) -> Vec<WorkspaceConfig> {
    let original_order: Vec<String> = workspaces.iter().map(|item| item.id.clone()).collect();
    let mut by_id: HashMap<String, WorkspaceConfig> = workspaces
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();

    let mut reordered = Vec::with_capacity(original_order.len());
    for id in workspace_ids {
        if let Some(workspace) = by_id.remove(id) {
            reordered.push(workspace);
        }
    }
    for id in original_order {
        if let Some(workspace) = by_id.remove(&id) {
            reordered.push(workspace);
        }
    }
    reordered
}

// 负责 workspaces.json 的线程安全读写与原子持久化。
pub struct WorkspaceStore {
    file_path: PathBuf,
    lock: Mutex<()>,
}

impl WorkspaceStore {
    pub fn new(file_path: PathBuf) -> Self {
        Self {
            file_path,
            lock: Mutex::new(()),
        }
    }

    // 列出全部工作区配置。
    pub fn list(&self) -> Result<Vec<WorkspaceConfig>, String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        self.read_unlocked()
    }

    // 新建或更新工作区配置，空 ID 会自动分配 UUID v4。
    pub fn save(&self, mut workspace: WorkspaceConfig) -> Result<WorkspaceConfig, String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;

        if workspace.id.trim().is_empty() {
            workspace.id = Uuid::new_v4().to_string();
        }
        workspace.group = workspace.group.trim().to_string();
        for panel in &mut workspace.panels {
            if panel.id.trim().is_empty() {
                panel.id = Uuid::new_v4().to_string();
            }
        }

        if let Some(existing) = workspaces.iter_mut().find(|item| item.id == workspace.id) {
            if workspace.last_used_at == 0 && existing.last_used_at > 0 {
                workspace.last_used_at = existing.last_used_at;
            }
            *existing = workspace.clone();
        } else {
            workspaces.push(workspace.clone());
        }

        self.write_unlocked(&workspaces)?;
        Ok(workspace)
    }

    // 按 ID 删除指定工作区。
    pub fn delete(&self, workspace_id: &str) -> Result<(), String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;
        workspaces.retain(|item| item.id != workspace_id);
        self.write_unlocked(&workspaces)
    }

    // 批量更新工作区中各面板的宽度比例。
    pub fn update_panel_ratios(
        &self,
        workspace_id: &str,
        ratios: HashMap<String, f64>,
    ) -> Result<(), String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;
        let workspace = workspaces
            .iter_mut()
            .find(|item| item.id == workspace_id)
            .ok_or_else(|| format!("未找到工作区: {workspace_id}"))?;

        for panel in &mut workspace.panels {
            if let Some(&ratio) = ratios.get(&panel.id) {
                if ratio.is_finite() && ratio > 0.0 {
                    panel.ratio = ratio;
                }
            }
        }

        self.write_unlocked(&workspaces)
    }

    // 按传入 ID 顺序重排工作区并持久化，未在列表中的已有工作区保持原相对顺序附在末尾。
    pub fn reorder(&self, workspace_ids: &[String]) -> Result<Vec<WorkspaceConfig>, String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let workspaces = self.read_unlocked()?;
        let reordered = apply_workspace_order(workspaces, workspace_ids);
        self.write_unlocked(&reordered)?;
        Ok(reordered)
    }

    // 原子更新单个工作区的所属分组并按传入 ID 顺序重排，空分组名表示移至未分组。
    pub fn move_to_group(
        &self,
        workspace_id: &str,
        group: &str,
        workspace_ids: &[String],
    ) -> Result<Vec<WorkspaceConfig>, String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;
        let target_group = group.trim().to_string();

        let target = workspaces
            .iter_mut()
            .find(|item| item.id == workspace_id)
            .ok_or_else(|| format!("未找到工作区: {workspace_id}"))?;
        target.group = target_group;

        let reordered = apply_workspace_order(workspaces, workspace_ids);
        self.write_unlocked(&reordered)?;
        Ok(reordered)
    }

    // 批量重命名工作区分组；目标名称为空时解散分组（移回未分组），目标名称已存在时合并至目标分组。
    pub fn rename_group(
        &self,
        old_group: &str,
        new_group: &str,
    ) -> Result<Vec<WorkspaceConfig>, String> {
        let source = old_group.trim();
        if source.is_empty() {
            return Err("原分组名称不能为空".to_string());
        }
        let target = new_group.trim();

        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;
        if source == target {
            return Ok(workspaces);
        }

        let mut changed = false;
        for workspace in &mut workspaces {
            if workspace.group.trim() == source {
                workspace.group = target.to_string();
                changed = true;
            }
        }

        if changed {
            self.write_unlocked(&workspaces)?;
        }
        Ok(workspaces)
    }

    // 批量将指定 ID 的工作区归入目标分组（单次原子写盘），分组名不能为空。
    pub fn assign_group(
        &self,
        group: &str,
        workspace_ids: &[String],
    ) -> Result<Vec<WorkspaceConfig>, String> {
        let target = group.trim();
        if target.is_empty() {
            return Err("分组名称不能为空".to_string());
        }
        if workspace_ids.is_empty() {
            return Err("请至少选择一个工作区".to_string());
        }

        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;
        let id_set: std::collections::HashSet<&str> =
            workspace_ids.iter().map(String::as_str).collect();

        let mut matched_count = 0usize;
        let mut changed = false;
        for workspace in &mut workspaces {
            if id_set.contains(workspace.id.as_str()) {
                matched_count += 1;
                if workspace.group != target {
                    workspace.group = target.to_string();
                    changed = true;
                }
            }
        }

        if matched_count == 0 {
            return Err("未找到匹配的工作区".to_string());
        }

        if changed {
            self.write_unlocked(&workspaces)?;
        }
        Ok(workspaces)
    }

    // 更新指定工作区的最近使用时间戳（毫秒）并返回最新配置。
    pub fn touch(&self, workspace_id: &str) -> Result<WorkspaceConfig, String> {
        let _guard = self.lock.lock().map_err(|_| "工作区存储锁异常".to_string())?;
        let mut workspaces = self.read_unlocked()?;
        let updated = {
            let workspace = workspaces
                .iter_mut()
                .find(|item| item.id == workspace_id)
                .ok_or_else(|| format!("未找到工作区: {workspace_id}"))?;

            workspace.last_used_at = now_epoch_ms();
            workspace.clone()
        };
        self.write_unlocked(&workspaces)?;
        Ok(updated)
    }

    fn read_unlocked(&self) -> Result<Vec<WorkspaceConfig>, String> {
        if !self.file_path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.file_path)
            .map_err(|err| format!("读取工作区文件失败: {err}"))?;
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        serde_json::from_str(&raw).map_err(|err| format!("解析工作区配置 JSON 失败: {err}"))
    }

    // 以 4 空格缩进序列化 JSON，先写临时文件再原子替换目标文件。
    fn write_unlocked(&self, workspaces: &[WorkspaceConfig]) -> Result<(), String> {
        if let Some(parent) = self.file_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("创建配置目录 {} 失败: {err}", parent.display()))?;
        }

        let mut buffer = Vec::new();
        let formatter = PrettyFormatter::with_indent(b"    ");
        let mut serializer = Serializer::with_formatter(&mut buffer, formatter);
        workspaces
            .serialize(&mut serializer)
            .map_err(|err| format!("序列化工作区配置失败: {err}"))?;
        buffer.push(b'\n');

        let tmp_name = format!(
            "{}.tmp",
            self.file_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("workspaces.json")
        );
        let tmp_path = self.file_path.with_file_name(tmp_name);

        fs::write(&tmp_path, &buffer).map_err(|err| format!("写入临时工作区文件失败: {err}"))?;
        fs::rename(&tmp_path, &self.file_path)
            .map_err(|err| format!("原子替换工作区文件失败: {err}"))?;
        Ok(())
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| dur.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store_path(test_name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("gulei-ops-test-{test_name}-{}", Uuid::new_v4()))
            .join("workspaces.json")
    }

    fn sample_workspace(id: &str) -> WorkspaceConfig {
        WorkspaceConfig {
            id: id.to_string(),
            name: "198 生产集群".to_string(),
            group: String::new(),
            host_alias: "198".to_string(),
            last_used_at: 0,
            panels: vec![
                PanelConfig {
                    id: "p1".to_string(),
                    panel_type: PanelType::Terminal,
                    title: "应用日志".to_string(),
                    ratio: 0.4,
                    startup_dir: "/var/log/app".to_string(),
                    startup_cmd: "tail -f app.log".to_string(),
                    refresh_interval_ms: 2000,
                },
                PanelConfig {
                    id: "p2".to_string(),
                    panel_type: PanelType::Monitor,
                    title: "资源监控".to_string(),
                    ratio: 0.6,
                    startup_dir: String::new(),
                    startup_cmd: String::new(),
                    refresh_interval_ms: 3000,
                },
            ],
        }
    }

    #[test]
    fn crud_ratios_touch_and_four_space_json_persistence() {
        let path = temp_store_path("crud");
        let store = WorkspaceStore::new(path.clone());

        assert!(store.list().unwrap().is_empty());

        // 空 ID 保存时应自动生成 UUID。
        let created = store.save(sample_workspace("")).unwrap();
        assert!(!created.id.is_empty());
        assert_eq!(store.list().unwrap().len(), 1);

        // 验证磁盘文件为 4 空格缩进且字段名符合 camelCase 约定。
        let raw_json = fs::read_to_string(&path).unwrap();
        assert!(raw_json.contains("\n    {\n        \"id\":"));
        assert!(raw_json.contains("\"hostAlias\": \"198\""));
        assert!(raw_json.contains("\"type\": \"terminal\""));
        assert!(raw_json.contains("\"type\": \"monitor\""));

        // 更新面板比例并校验结果。
        let mut ratios = HashMap::new();
        ratios.insert("p1".to_string(), 0.25);
        ratios.insert("p2".to_string(), 0.75);
        store.update_panel_ratios(&created.id, ratios).unwrap();

        let after_ratio = store.list().unwrap();
        assert!((after_ratio[0].panels[0].ratio - 0.25).abs() < f64::EPSILON);
        assert!((after_ratio[0].panels[1].ratio - 0.75).abs() < f64::EPSILON);

        // touch 应写入非零毫秒时间戳并返回最新配置，再次 save 时若 lastUsedAt 为 0 应保留原时间戳。
        let touched_ws = store.touch(&created.id).unwrap();
        assert!(touched_ws.last_used_at > 0);
        let touched = store.list().unwrap();
        assert_eq!(touched[0].last_used_at, touched_ws.last_used_at);
        let saved_ts = touched[0].last_used_at;

        let mut updated = created.clone();
        updated.name = "198 更新名称".to_string();
        updated.last_used_at = 0;
        let saved = store.save(updated).unwrap();
        assert_eq!(saved.name, "198 更新名称");
        assert_eq!(saved.last_used_at, saved_ts);

        // 删除后列表应为空。
        store.delete(&created.id).unwrap();
        assert!(store.list().unwrap().is_empty());

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn deserializes_panel_defaults_when_optional_fields_omitted() {
        let json = r#"{
            "id": "p1",
            "type": "terminal",
            "title": "终端",
            "ratio": 1.0
        }"#;
        let panel: PanelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(panel.startup_dir, "");
        assert_eq!(panel.startup_cmd, "");
        assert_eq!(panel.refresh_interval_ms, 2000);
    }

    #[test]
    fn reorders_workspaces_and_preserves_unlisted_entries() {
        let path = temp_store_path("reorder");
        let store = WorkspaceStore::new(path.clone());

        store.save(sample_workspace("ws-a")).unwrap();
        store.save(sample_workspace("ws-b")).unwrap();
        store.save(sample_workspace("ws-c")).unwrap();

        let reordered = store
            .reorder(&[
                "ws-c".to_string(),
                "ws-a".to_string(),
                "ws-c".to_string(),
                "ws-missing".to_string(),
            ])
            .unwrap();
        let ids: Vec<&str> = reordered.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["ws-c", "ws-a", "ws-b"]);

        let persisted = store.list().unwrap();
        let persisted_ids: Vec<&str> = persisted.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(persisted_ids, vec!["ws-c", "ws-a", "ws-b"]);

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn deserializes_legacy_workspace_without_group_and_trims_group_on_save() {
        let legacy_json = r#"{
            "id": "ws-legacy",
            "name": "旧版工作区",
            "hostAlias": "198",
            "panels": []
        }"#;
        let parsed: WorkspaceConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.group, "");
        assert_eq!(parsed.last_used_at, 0);

        let path = temp_store_path("group-trim");
        let store = WorkspaceStore::new(path.clone());
        let mut ws = sample_workspace("ws-g1");
        ws.group = "  公司内网  ".to_string();

        let saved = store.save(ws).unwrap();
        assert_eq!(saved.group, "公司内网");

        let serialized = serde_json::to_value(&saved).unwrap();
        assert_eq!(serialized["group"], "公司内网");
        assert_eq!(serialized["hostAlias"], "198");

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn moves_workspace_between_groups_and_renames_or_ungroups_atomically() {
        let path = temp_store_path("groups");
        let store = WorkspaceStore::new(path.clone());

        let mut ws_a = sample_workspace("ws-a");
        ws_a.group = "公司内网".to_string();
        let mut ws_b = sample_workspace("ws-b");
        ws_b.group = "公司内网".to_string();
        let mut ws_c = sample_workspace("ws-c");
        ws_c.group = "个人公网".to_string();

        store.save(ws_a).unwrap();
        store.save(ws_b).unwrap();
        store.save(ws_c).unwrap();

        // 跨组移动并同时调整顺序。
        let moved = store
            .move_to_group(
                "ws-b",
                " 个人公网 ",
                &["ws-a".to_string(), "ws-b".to_string(), "ws-c".to_string()],
            )
            .unwrap();
        assert_eq!(moved[1].id, "ws-b");
        assert_eq!(moved[1].group, "个人公网");

        // 不存在的工作区应返回错误。
        assert!(store.move_to_group("ws-missing", "测试", &[]).is_err());

        // 重命名分组批量更新匹配工作区。
        let renamed = store.rename_group("个人公网", " 外部服务器 ").unwrap();
        assert_eq!(renamed[0].group, "公司内网");
        assert_eq!(renamed[1].group, "外部服务器");
        assert_eq!(renamed[2].group, "外部服务器");

        // 重命名到已有分组名时自动合并。
        let merged = store.rename_group("外部服务器", "公司内网").unwrap();
        assert!(merged.iter().all(|item| item.group == "公司内网"));

        // 目标名称为空时解散分组，成员全部回到未分组。
        let ungrouped = store.rename_group("公司内网", "   ").unwrap();
        assert!(ungrouped.iter().all(|item| item.group.is_empty()));

        // 空原分组名应拒绝操作。
        assert!(store.rename_group("  ", "新分组").is_err());

        // 批量将多个工作区分配至新分组。
        let assigned = store
            .assign_group(" 公司内网 ", &["ws-a".to_string(), "ws-c".to_string()])
            .unwrap();
        assert_eq!(assigned[0].group, "公司内网");
        assert_eq!(assigned[1].group, "");
        assert_eq!(assigned[2].group, "公司内网");

        // 空分组名、空列表或无匹配 ID 均应返回错误。
        assert!(store.assign_group("  ", &["ws-a".to_string()]).is_err());
        assert!(store.assign_group("测试组", &[]).is_err());
        assert!(store
            .assign_group("测试组", &["ws-missing".to_string()])
            .is_err());

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}
