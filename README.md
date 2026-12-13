# Armillary Client

[Armillary 总览](https://github.com/Violaria/Armillary/blob/main/README.md) · [协议](https://github.com/Violaria/Protocol/blob/main/README.md) · [内核](https://github.com/Violaria/Kernel/blob/main/README.md) · [服务端](https://github.com/Violaria/Server/blob/main/README.md)

**Client 同时提供操作界面和执行节点。** 作为操作端，它向 Armillarium 提交输入、展示事件和处理审批。作为执行端，它在工作区所在的机器上核验权限、运行程序、读写文件并保存回执。两种角色可以分布在不同机器。

[工作台](#工作台) · [会话恢复](#会话恢复) · [设备管理](#设备管理) · [异地接入](#异地设备接入) · [文件传输](#文件传输与完整性校验) · [构建与验证](#构建与验证)

| 入口 | 代码位置 | 本端负责的状态 |
| --- | --- | --- |
| 原生 CLI 与交互终端 | [cli](cli) · [orchestration](orchestration) | 命令解析、提交与订阅、会话切换、终端布局 |
| 网页控制台 | [web](web) | 视图、草稿、事件游标和待确认输入 |
| 客户端核心 | [core](core) | 服务连接、设备身份、工作区和本机执行记录 |
| 编辑器扩展 | [editors](editors) | 当前项目、选区和诊断上下文 |

## 工作台

### 网页控制台

![网页会话右侧同时显示上下文用量、当前配方、模型和工作区](images/readme/inspector.png)

分析基准数据时，展开右侧的会话详情即可核对当前模型、工作区和上下文余量，无须离开对话。

- **会话视图**　星图呈现会话关系，标签页管理并行会话。消息、附件和工具活动按时间排列，调用详情包含模型请求、执行过程与产物。侧栏汇总任务备忘、上下文用量、配方和当前执行状态。输入区与历史记录独立布局。
- **关注视图**　跨会话汇总待审批、待决定和待核实事项，同时列出中断、失败和新近完成的任务。操作者可从条目直接定位原会话与相关操作。已读状态随账号跨设备同步，窗口布局分别保存在各客户端。
- **多实例与草稿**　浏览器可同时连接多个 Armillarium 实例，各连接独立维护凭据和事件游标。
  - 输入草稿按实例、会话和标签页分别保存。
  - 已提交但尚未确认的请求单独保存。刷新或重试时沿用原请求标识，避免把后续编辑当作原任务重新提交。
- **资源管理**　实例页列出模型目录及连接状态，配方页展示组件关系，网关页提供用量统计与单次调用记录，设备页管理文件夹、程序和终端。配置编辑器提供表单与结构化视图。窄屏布局支持面板切换，控件说明兼容鼠标悬停与键盘聚焦。

![工具调用详情列出 Read 参数和 benchmark.csv 原文](images/readme/receipt.png)

点开「读取文件」，右侧显示传给工具的路径和返回的 CSV 行。对照左侧的结论，可以直接核算吞吐量的增幅。

### 终端与编辑器

![交互终端续接同一会话，显示文件读取回执和推理基准分析结果](images/readme/terminal.png)

<details>
<summary>查看会话切换、上下文计量与自动压缩</summary>

![通过 /session list 切换工作区内的会话](images/readme/sessions.png)

![通过 /session context 查看本次请求的输入用量与剩余额度](images/readme/context.png)

![通过 /autocompact 110k 设置下次运行使用的压缩窗口](images/readme/compression.png)

</details>

<details>
<summary>查看模型参数与会话审批模式</summary>

![通过 /settings 修改会话模型与采样参数](images/readme/settings.png)

![演示会话切换为全部批准模式](images/readme/approval.png)

图中的 `/approve all` 用于演示审批状态。该模式仍受服务端授权和设备本机权限约束。

</details>

`armillary` 与 `arml` 是同一 Rust 客户端的两个命令入口。

- **交互终端**
  - 通过空间、标签页与分屏组织会话，布局保存在本机。在 herdr 窗格中，终端可报告当前会话的工作、空闲或等待人工处理状态。
  - 支持流式 Markdown、中文输入和宽字符排版。可通过键盘审阅文件差异、处理审批及管理后台作业。
  - 命令行提供 `--json` 结构化输出，供脚本调用。
- **远程项目与编辑器**
  - **SSH**　客户端在远程目录中工作，访问 Armillarium 所需的长期密钥保留在操作者的计算机上。
  - **VS Code**　扩展向项目会话提供当前文件、选区和诊断信息，支持在编辑器中定位相关代码。
  - **设备工具**　可通过本机浏览器读取开发服务器渲染出的页面，按单元格编辑 Jupyter 笔记本，或在任务结束时发送桌面通知。
- **文件恢复**　项目会话可按轮次查看文件工具的修改记录，将相关文件恢复到修改前的状态。如果其中任何文件已被其他程序改动，系统拒绝整批恢复，避免覆盖后续工作。

#### 星空时钟与虚拟伙伴

![交互终端大厅中的星空时钟、会话动态和快捷键](images/readme/lobby.png)

在终端大厅查看最近的会话动态，按 `F2` 切换会话。

- **星空时钟**　终端大厅及空白会话根据观测地点和当前时刻绘制地平线以上的天空。恒星与银河的位置随恒星时变化。太阳高度决定天空亮度与晨昏效果，月亮按实际方位和月相呈现。像素前景按时段和节日切换，显示状态可独立设置。
- **虚拟伙伴**　操作者可为伙伴命名，互动记录与问候设置跨项目保留。

![网页星空舞台按时段选择终端大厅中的像素景物](images/readme/sky.png)

在网页端切换到「夜晚」，选择这个时段允许出现的景物。

### 界面语言与本地化

网页控制台与终端共用术语与消息资源。配置标识、工具名和协议中的故障代码在各语言间保持一致。

- **网页控制台**　支持简体中文、繁体中文、英语、拉丁语、法语、德语、西班牙语、巴西葡萄牙语、意大利语、俄语、希腊语、日语、阿拉伯语、希伯来语、波斯语、梵语和昆雅语。提供腾格瓦字母转写，并为从右向左书写的语言调整布局。
- **终端**　按文字系统的显示条件提供语言选项。昆雅语使用拉丁字母。终端无法可靠排版的文字采用可用的同语言版本或回退至英语。

## 会话恢复

当用户提交输入后立刻断网，先区分未提交草稿、等待确认的请求和已受理任务。

- **草稿**　按服务实例、会话和标签页隔离。切换连接时保留未发送编辑。
- **等待确认**　保留原始内容和提交标识。重试同一请求时沿用该标识，后续编辑另行提交。
- **已受理**　按已确认的事件游标续读。历史事件无法补齐时重新获取会话快照，保留本地草稿。关闭一个视图不会终止服务端任务。

从 [SessionProjection.rs](core/src/SessionProjection.rs) 可查看事件如何更新会话视图。若另一个客户端已经处理某项审批，本端应以服务端返回的决定为准。

---

## 设备管理

设备是接入 Armillarium 的计算机或虚拟机。设备向会话提供已授权的文件夹、程序和交互式终端，并在本机执行文件操作与命令。工作区绑定确定操作的执行位置和权限范围。

### 设备登记与跨设备执行

- **文件夹工作区**　首次访问项目目录时，客户端请求确认授权范围。文件操作与命令在设备本地执行。Armillarium 管理模型调用、会话记录和审批。设备可在终端关闭后维持后台连接，也可在用户登录系统时自动上线。
- **远程程序与设备选择**
  - **程序授权**　程序须在设备本机登记并获得服务端授权。程序内容发生变化后，原授权自动撤回。
  - **配方权限**　命令执行、文件传输和交互终端可分别授权。
  - **自动选择**　按平台、程序、GPU、内存与显存要求筛选在线且授权有效的设备。若有多个候选，优先选择运行中作业最少的设备。
- **设备终端**　交互式终端复用设备与 Armillarium 之间的连接，无须额外开放入站端口。智能体与获准的操作者可同时操作同一终端，按输出位置补读记录、发送输入或调整窗口大小。
- **离线与恢复**　每台设备拥有稳定的身份标识、独立凭据和有效期明确的租约。
  - 工作区设备离线时，会话仍可对话。操作者可将新消息设为设备上线后再处理。
  - 允许等待的任务显示目标设备和等待期限。重连后系统查询原任务的执行状态，未经授权不得改派其他设备。

#### 设备卡片与硬件详情

- **设备卡片**　显示在线状态、处理器、内存、GPU、终端权限与运行中的任务。名称和图标可区分工作站、集群、云主机、HTPC、NAS、堡垒机、交换机、虚拟机和容器等设备。
- **硬件详情**　列出磁盘、网络地址、链路速率和硬件上报时间。内存信息包含总容量，以及设备能够报告的 DDR 代际、模组类型、条数与运行速率。

![七台实际设备与六种示例节点同屏，逐台显示 CPU、内存、显卡和授权情况](images/readme/devices.png)

第 1–7 台来自实际部署。第 1 台使用别名，设备标识、路径和程序清单已替换。第 8–13 台采用下表的示例配置，核心数和线程数均按单机合计。

![Prism 详情中展开的处理器、内存和显卡信息](images/readme/hardware.png)

点开 Prism 就能逐项核对硬件。要判断任务能否执行，还须检查相应程序与工作区的授权。

| 演示设备 | 单机配置 | 参考 |
| --- | --- | --- |
| CPU HPC · cn042 | 2 × EPYC 9965，384 核 768 线程，24 × 256 GiB DDR5 RDIMM | [Supermicro AS-2126HS-TN](https://store.supermicro.com/us_en/systems/rackmount/rackmount-2u/2u-dp-rack-servers/2u-hyper-as-2126hs-tn.html) · [AMD](https://www.amd.com/en/products/processors/server/epyc/9005-series/amd-epyc-9965.html) |
| NVIDIA DGX B300 | 2 × Xeon 6776P，128 核 256 线程，4 TiB DDR5，8 × B300 | [NVIDIA 系统规格](https://docs.nvidia.com/dgx/dgxb300-user-guide/introduction-to-dgxb300.html) · [Intel](https://www.intel.com/content/www/us/en/products/sku/243691/intel-xeon-6776p-processor-336m-cache-2-30-ghz/specifications.html) |
| H200 训练集群 · gpu08 | 2 × Xeon Platinum 8592+，128 核 256 线程，4 TiB DDR5，8 × H200 SXM 141 GB | [Dell PowerEdge XE9680](https://www.dell.com/en-us/infohub/articles/hopper-to-blackwell-dell-poweredge-h200-vs-b200-llm-inference-performance-2) |
| HTPC · Desktop | Ryzen 9 9950X3D2，16 核 32 线程，4 × 64 GiB DDR5 UDIMM，桌面版 GeForce RTX 5090 32 GB | [塔式整机](https://www.punchtechnology.co.uk/product/amd-ryzen-9-9950x3d2-rtx-5090-workstation/) · [AMD](https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-9-9950x3d2-dual-edition.html) · [华硕主板](https://www.asus.com/motherboards-components/motherboards/prime/prime-x870-p-wifi/techspec/) |
| NVIDIA DGX Spark | GB10，20 核 Arm CPU，128 GB LPDDR5X 统一内存 | [NVIDIA DGX Spark](https://www.nvidia.com/en-us/products/workstations/dgx-spark/) |
| 堡垒机 · bastion-01 | m8i.metal-96xl，2 × Xeon 6975P-C，192 核 384 线程，1,536 GiB DDR5 | [AWS 裸金属实例](https://docs.aws.amazon.com/ec2/latest/instancetypes/gp.html) · [SPEC 实测配置](https://open.spec.org/jbb2015/results/res2026q2/jbb2015-20260528-01730.html) |

HTPC 按塔式整机的处理器和主板共同支持的上限扩容，原机标配 64 GB。堡垒机按高密度远程会话接入场景选型，普通 SSH 跳板机可按实际并发量缩减配置。

GPU 一栏按设备上报的显存求和。这里采用单卡 [B300 的 275,040 MiB](https://inference-sim.github.io/blis-catalog/latest/reference/hardware/) 和 [H200 的 143,771 MiB](https://documentation.nokia.com/cgi-bin/dbaccessfilename.cgi/3HE21918AAAATQZZA_V1_AI-DC%20Nokia%20Validated%20Design%20-%20NVIDIA.pdf#page=45) 作为示例读数。八卡合计值不能直接用作单卡分配上限。Spark 的 CPU 与 GPU 共用统一内存，不重复计入独立显存。

![CPU 节点逐项授权 srun 和 mpirun，并限制解释器](images/readme/programs.png)

**程序授权**　展开示例计算节点的程序列表。允许提交作业和启动 MPI 进程，并不会同时开放 Python 解释器。

![在计算节点查看 training、benchmark 和 reports 的独立工作区入口](images/readme/folders.png)

**工作区范围**　同一台机器可以分别登记训练、基准和报告目录，便于把会话限定在对应项目。

### 异地设备接入

异地节点主动连接 Armillarium，通过服务器发送事件（SSE）接收任务，并向服务端提交执行结果。位于网络地址转换（NAT）之后的设备也能提供文件访问、程序执行和交互式终端，无须为这些操作开放入站端口。

**只接入执行节点时，公网无需开放控制台。** 在可信管理端签发配对授权，将节点配置为连接设备专用端口。节点只持有自己的设备凭据。远程管理和浏览器登录仍需能访问管理入口。

#### 选择设备地址

节点通过 `--endpoint` 指定从设备侧可达的地址。裸地址使用加密 TCP，省略端口时默认连接 443。通过 HTTPS 反向代理接入时显式指定 `wss://`。

| 接入路径 | 节点填写的地址示例 | 转发关系 |
| --- | --- | --- |
| 局域网直连 | `192.168.10.100:8643` | 直达 Armillarium 的设备监听端口 |
| IPv6 直连 | `[2001:db8::10]:8643` | 直达设备端口，IPv6 字面量用方括号包围 |
| 公网 IP 或 DDNS | `203.0.113.55:18643` 或 `home.example:18643` | 路由器将公网 TCP 端口转发到内网设备端口 |
| FRP 透传 | `vps.example:28643` | 内网侧主动连到 VPS，VPS 通过隧道转发 TCP |
| HTTPS 反向代理 | `wss://devices.example` | 代理处理 WebSocket 升级，直接回源或经 FRP 回源 |

设备入口决定节点如何连接 Armillarium。[模型请求的网络出口](https://github.com/Violaria/Armillary/blob/main/README.md#跨设备推理与网络出口)取决于发起请求的服务器。若工作站上的程序自行调用外部 API，该流量遵循工作站的网络策略。

#### 首次配对

![选择新增设备或已有设备，再生成一次性配对码](images/readme/pair.png)

先选「新设备」或要重新配对的已有设备。图中尚未签发配对码。

以下命令使用发行版的 `arml` 入口。假设服务端已配置独立监听，节点已通过可信渠道取得 `host.json`，管理者已单独交付未使用的 `grant.json`。两份文件分别用于核验服务身份和兑换设备授权。

```sh
arml --json device verify --endpoint 192.168.10.100:8643 --trust-file host.json
arml device join --endpoint 192.168.10.100:8643 --trust-file host.json --pairing-file grant.json
arml device connect --endpoint 192.168.10.100:8643
```

先核验入口，再兑换一次性授权，最后建立持续连接。设备端不需要管理密钥。若兑换结果不明，应先在管理端核对登记状态。握手与凭据的使用范围见[设备协议](https://github.com/Violaria/Protocol/blob/main/README.md#身份核验与一次性配对)。

#### 地址切换与断线恢复

![设备专用入口显示 TCP 和 WebSocket 连接、TLS 版本、密钥交换与地址迁移命令](images/readme/connections.png)

这是示例连接列表。上方显示设备专用监听地址，逐行可查承载方式、TLS 版本和密钥交换算法。展开底部说明可查看换址命令。

设备身份由服务实例和设备标识共同确定，与接入地址分开保存。

- **切换地址**　笔记本从局域网移至异地后，操作者可显式切换至同一服务的公网入口。新入口通过身份核验并成功续约后，客户端才更新地址。原设备编号、文件夹授权、任务回执与传输进度继续有效。
- **临时断线**　节点自动重连原入口并重新核验身份。核验失败时保留原配置，禁止自动改用管理入口。
- **凭据吊销或租约到期**　操作者可为原设备签发接续授权。

例如，将原先在局域网内配对的节点移到异地，先停止原连接，再指定原入口和新的 WSS 地址。

```sh
arml device connect --endpoint wss://devices.example \
  --from-endpoint 192.168.10.100:8643 --trust-file host.json
```

[DeviceEndpoint](core/src/DeviceEndpoint) 负责独立连接和配对。[Member.rs](core/src/DeviceEndpoint/Member.rs) 负责设备成员请求。管理端签发授权和节点兑换授权使用不同入口。

### 文件传输与完整性校验

同一 Armillarium 实例下，通过不同入口连接的设备可以互传文件和目录。每次传输均作为独立作业跟踪。无论文件经过哪条路径，服务端均负责授权、审批、进度记录和签收。

| 传输方式 | 数据路径 | 服务端职责 |
| --- | --- | --- |
| 直传（Direct） | 两台设备直接建立加密连接 | 协调连接，文件内容直接在设备间传送 |
| 实时转接（Bridge） | 两端分别连接 Armillarium，由服务端转发双方加密的数据流 | 仅转发密文，文件内容不落盘 |
| 分块中转（Relay） | 发送端分块上传，接收端下载并签收 | 按容量配额和保留期限暂存分块，断线后仅补传缺失部分 |

- **传输前**　审批预览列出源路径、目标路径、文件数、总大小和 SHA-256 摘要。覆盖已有文件时还须核对目标文件原有的摘要。
- **传输后**　接收端完成写入与校验后，文件才在目标路径可见。

### 从设备调用追到本机

设备通过 SSE 接收调用后，根据绑定定位本机项目。涉及修改时，在执行前重新核对授权和文件版本。实际结果以调用标识对应的回执为准。连接恢复后复用已有结果，避免重复写入。

- [Project](core/src/Project) 管理本机项目和目录操作。
- [DeviceTransfers.rs](core/src/DeviceTransfers.rs) 处理设备侧传输。
- [Kernel 的执行规则](https://github.com/Violaria/Kernel/blob/main/README.md#工具派发与结果校验)说明重放请求与回执不匹配时如何处理。

## 构建与验证

Rust 端使用 [rust-toolchain.toml](rust-toolchain.toml) 固定的工具链和 Python 3。网页构建使用 Node.js 22.18 以上版本及 npm。仓内包含 Protocol 和 Kernel 的固定制品。

```sh
python3 tools/checkBoundaries.py
cargo test --workspace --locked
npm ci --ignore-scripts
npm run check
npm test
npm run build
```

[package.json](package.json) 定义语言资源、配置表单、校验器和网页构建步骤。网页静态资源随 Armillarium 发行，源码与前端测试保留在 Client 仓库。跨仓组装见[集成说明](https://github.com/Violaria/Armillary/blob/main/README.md#运行平台与源码组织)。

这份公开源码快照仅包含筛选后的实现与资料。
