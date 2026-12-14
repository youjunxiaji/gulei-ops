# 实时监控与工作区存储

## 关键文件路径

- 实时监控采集与解析：`src-tauri/src/monitor.rs`、`src-tauri/src/docker_detail.rs`
- 工作区配置存储：`src-tauri/src/workspace_store.rs`
- 前端监控与图表组件：`src/components/MonitorPane.vue`、`src/components/GpuMonitorCard.vue`、`src/components/SparklineChart.vue`、`src/components/DockerDetailDrawer.vue`

## 免 Agent 实时状态采集

- 监控复用当前工作区主机的 `SshPool` 连接，每次采样开启一个轻量 `exec` 通道执行合并单行命令，一次往返采集全部原始数据：
    - `/proc/stat` 首行：与上一次采样计算差值，得出实时 CPU 使用率百分比；同步通过 `nproc`（回退 `/proc/cpuinfo`）采集逻辑核数 `cpuCores`；
    - `/proc/loadavg`：解析 1M / 5M / 15M 系统负载；
    - `/proc/meminfo`：优先取 `MemTotal` 与 `MemAvailable`，旧内核缺失 `MemAvailable` 时自动回退为 `MemFree + Buffers + Cached`；
    - `/proc/net/dev`：汇总物理网卡下行（RX）与上行（TX）累计字节及错包/丢包计数并结合上次采样时间差算出总吞吐速率（B/s）与丢包率（`netErrorPerSec`），默认排除 `lo` 与常见容器/虚拟网桥（`docker*`、`br-*`、`veth*`、`virbr*`、`cni*` 等）避免重复计费，若无物理网卡则自动回退汇总非 `lo` 接口；
    - `/proc/pressure/{cpu,memory,io}`：在支持 Linux PSI（4.20+）的主机上按需读取首行 `some avg10` 停顿占比（%），旧内核缺失时返回 `null` 不影响其他指标；
    - `df -P -B1 -x tmpfs -x devtmpfs -x squashfs -x overlay`（不兼容时回退 `df -P -k` 并换算字节）：按挂载点去重，并将 `/` 排序置顶；
    - `docker ps -a`（Tab 分隔格式化输出）：按运行状态优先级（运行中、重启中、已暂停等）与名称排序并统计运行数；未安装 Docker、无 daemon 权限或服务未运行时返回结构化可用性状态与提示，不影响其余系统指标采集；
    - `nvidia-smi`（CSV 无表头无单位格式）：自动探测远端是否安装且存在可用 NVIDIA GPU，采集各卡索引、UUID、型号、驱动版本、算力/显存带宽利用率、显存占用（MiB 换算字节）、温度、功耗/上限、风扇转速与 P-State，并关联 `--query-compute-apps` 显存占用进程及 `ps` 补全运行用户与启动命令（同卡重复 PID 合并累加显存、按显存降序排列）；无 GPU 主机或驱动未就绪时返回 `null`（前端自动隐藏 GPU 板块），`[N/A]` / `[Not Supported]` 字段按可空降级处理。
- 首次连接执行间隔 200ms 的快速双采样，使面板首帧即展示真实 CPU 使用率与网络收发速率，避免首帧全 0。
- `MonitorSnapshot` 对 `load1m`、`load5m`、`load15m` 显式标注 `#[serde(rename = "...")]`，避免 serde 对下划线加数字的默认转换与前端类型不一致。
- 通过命令通道支持 `refresh_monitor`（立即采样）、`set_monitor_paused`（暂停/恢复）与 `stop_monitor`（立即中止 Tokio 任务并释放 SSH 连接引用）；前端在工作区不可见或主窗口失焦时通过 `set_monitor_paused` 自动暂停后端轮询，恢复可见且未手动暂停时解除暂停并由后端立即采样一帧。
- 仅在前端保留最近 48 个点（可视窗口固定 44 个采样间隔，默认 2s 间隔约 88s 窗口，其余点数用于左右边缘平滑滚动缓冲）的滚动内存序列，不写任何历史时序数据库。
- Docker 容器详情采用按需只读采集（`inspect_docker_container`）：校验容器标识并经单引号安全转义后，在复用 SSH 连接上单次往返执行 `docker inspect`（运行中容器追加 `docker stats --no-stream`），解析基础配置、健康检查、端口映射、数据卷挂载、网络与实时资源占用，不拖慢定时轮询。

## `workspaces.json` 持久化

- 存储路径为 Tauri `app_config_dir` 下的 `workspaces.json`（macOS 位于 `~/Library/Application Support/com.gulei.ops/workspaces.json`），文件根结构为 `WorkspaceConfig[]` JSON 数组；每个工作区通过可选 `group` 字符串（默认空串表示未分组）表达轻量分组，保持向后兼容。
- `WorkspaceStore` 使用互斥锁保护并发读写，序列化采用 4 空格缩进的 `PrettyFormatter`，先写同目录 `workspaces.json.tmp` 再 `rename` 原子替换，防止异常退出损坏配置。
- 新增工作区或新增面板传入空 `id` 时自动分配 UUID v4，`save` 自动裁剪 `group` 首尾空白；`update_panel_ratios` 仅接受有限正数比例；`reorder` 按传入 ID 顺序重排数组并保留未列出的已有工作区原相对顺序；`move_to_group` 在单次写盘中同时更新指定工作区 `group` 并重排数组；`rename_group` 批量修改匹配分组的工作区（目标为空串即解散分组，目标已存在即合并分组）；`assign_group` 批量将选中的多个工作区原子归入指定分组；`touch` 更新 `lastUsedAt` 毫秒时间戳并返回更新后的工作区对象。
