# NT36536 `smooth_level` / `sensitive_level` 固件分析

状态：已完成固件静态分析；实机对比测试待做。

## 1. 命令、变量位置与 DT 取值

两个参数不是固件阈值表里的 0..255 强度，而是驱动通过 `0x7F` 扩展 host command 直接写入 DLM 的两个字节：

| host command | 固件变量 | DLM 地址 | DLM 文件偏移 | DLM 初始值 |
|---|---|---|---|---|
| `0x7F 0x0C <v>` (`sensitive_level`) | `sensitive_level` | `0x115762` | `0x15762` | `0xFF` |
| `0x7F 0x0D <v>` (`smooth_level`) | `smooth_level` | `0x115761` | `0x15761` | `0xFF` |
| `0x7F 0x25 <v>` (pen jitter) | pen jitter | `0x115760` | `0x15760` | `0xFE` |

固件分发路径：

* `0x7F` 子命令表在 `0x53bc`（表基址 `0x53d0`，索引 `subcmd - 0x0C`）。
* `0x0C -> 0x5486`：读 `0x130952`（host command 参数），写 DLM `0x115762`。
* `0x0D -> 0x5490`：读 `0x130952`，写 DLM `0x115761`。
* `0x25 -> 0x549a`：写 DLM `0x115760`。
* 驱动初始化/场景切换日志中会看到 `nvt_smooth_lv_set` / `nvt_sensitive_lv_set`。

DTS 数组（`nt36536@0` 节点）：

| proc 写入值（index） | 0 | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|---|
| `touchpanel,smooth-level` raw | `0xFF` | `0x20` | `0x40` | `0x60` | `0x80` | `0xFE` |
| `touchpanel,sensitive-level` raw | `0xFF` | `0x14` | `0x0F` | `0x0C` | `0x0A` | `0x05` |
| `touchpanel,sensitive-level-charging` raw | `0xFF` | `0x1E` | `0x14` | `0x0F` | `0x0C` | `0x07` |

`smooth-level-charging` 未在 DT 中提供，驱动回退到正常数组。

### `/proc/touchpanel/{smooth,sensitive}_level` 的真实语义

`touchpanel_common_driver.c` 的 proc 处理：

* `cat` 返回的是 **chosen index（0..5）**，不是 raw 字节。
* 写入 `0..5`：选择对应 DT 下标，再发该下标的 raw 值。
* 写入负数 `-v`：直接把 `v` 作为 raw 字节发送（不改变 chosen index），可用于测试任意 raw 值。
* 写入 `>=6` 的普通正数会被截到 index 5。
* 因此旧笔记里的 `echo 255 > sensitive_level` 实际发送的是 index 5 的 raw `0x05`；
  `echo 0 > smooth_level` 发送的是 index 0 的 raw `0xFF`。

初始 DLM 镜像和固件启动复位值都是 `pen_jitter=0xFE, smooth=0xFF, sensitive=0xFF`。
启动早期 pstore 中驱动首次下发的是 `smooth=255, sensitive=255`；之后 Android/触控场景服务可能通过 proc 改写 chosen index（测试前先 `cat` 并记录）。

## 2. `smooth_level`：只选择滤波速度阈值来源，不是 0..255 强度

唯一读取 `smooth_level` 的代码是坐标平滑函数 `0x1b2f4` 中的 `0x1b388`：

```text
if (smooth_level != 0xFF):
    lower = 40; upper = 180                 # 固定路径
else:
    lower = *(u16 *)(config + 30)           # 动态 config 路径
    upper = *(u16 *)(config + 32)
```

当前活动 config 指针 `[gp-596]` 指向 DLM `0x114e38`，其字段为：

| config 字段 | 值 | 含义 |
|---|---:|---|
| `+28` | `0x14` (20) | 快速移动时的平滑目标（0.1 样本单位，约 2 个样本） |
| `+29` | `0x3C` (60) | 慢速移动时的平滑目标（约 6 个样本） |
| `+30` (u16) | `0x0028` (40) | 动态路径 lower（= 距离 metric 4） |
| `+32` (u16) | `0x00B4` (180) | 动态路径 upper（= 距离 metric 18） |

因此：

* `smooth_level` 的 raw 值只要不是 `0xFF`，**0x00..0xFE 全部走同一分支**，没有任何数值
  强度差别；`0xFE` 不是“关闭”，`0x00` 也不是“关闭”。
* raw `0xFF` 只切换为读取 config `+30/+32`。当前 DLM 里这两个字段本来就是 `40/180`，
  与固定分支完全相同。也就是说，在默认/stock DLM 配置下，DT 的 6 个 smooth 档位
  **静态推断完全等效**；除非运行场景修改了 config `+30/+32`，否则改 smooth 命令
  不会改变任何行为。
* 真正的平滑强度由 config `+28/+29` 和运动速度自适应决定，而不是 `smooth_level` 命令。

平滑函数的具体流程（`0x1b2f4` 区域，调用点 `0x1c1f2`）：

1. `0x1b23c` 计算当前坐标与参考坐标的距离 metric：`sqrt(dx²+dy²) * 100`，即
   `metric = 10 * internal_distance`。
2. 内部坐标是显示像素的 10 倍（DT：display `2400x3392`，panel `24000x33920`）。
   所以固定下限 40 / 上限 180 对应约 **0.4 px / 1.8 px** 的手指移动量。
3. `metric <= lower`：使用 `t1 = config[29]`（慢速，约 6 样本平均，平滑更强）。
   `metric >= upper`：使用 `t0 = config[28]`（快速，约 2 样本平均，跟手更好）。
   中间线性插值。
4. 每个 slot 有 16 点原始坐标环形缓冲；按当前平滑目标计算权重/样本数并输出平均坐标。
   第一帧（主状态 1）直接输出原始坐标，不做平滑。

结论：`smooth_level` 不影响扫描率、按下/抬起判定或首帧延迟；在当前 DLM 配置下 6 个
DT 档位预计无可观测差异。要真正调平滑强弱，需要改 config `+28/+29`（或打补丁改变
平滑窗口/插值），而不是写 `0x7F 0x0D`。

## 3. `sensitive_level`：控制坐标稳定/死区滤波（不是 ADC 门限）

`0x115762` 的读取点：

| ILM 地址 | 所在函数 | 作用 |
|---|---|---|
| `0x1b8f6` / `0x1b948` / `0x1b9a2` | `0x1b8f4` | 稳定器状态计数、T 值、辅助状态提升 |
| `0x1bfd2` | `0x1bf18` | 主状态 1（新触摸）时初始化辅助滤波状态 |
| `0x1bd36` | `0x1bcea` | 运动死区/平滑混合的阈值 |
| `0x1bb9c` | `0x1bb4e` | 低速运动 gate 阈值（仅判断是否 `0xFF`） |

### 3.1 死区 T（核心影响）

死区阈值 `T` 存储在每 slot 的计时/阈值数组（`gp-2456` 起，4 字节/slot）中：

```text
raw != 0xFF:  T = raw << 3              # 内部坐标单位 = 8 * raw
raw == 0xFF:  T 使用场景默认值（如 240 / 400；非 0xFF 的 raw 在场景 mode 3 下另有 +15 处理）
```

内部坐标是显示像素的 10 倍，所以 `T` 换算成显示像素约为 `0.8 * raw`：

| sensitive index | raw | T（内部） | ≈ 显示像素死区 |
|---|---:|---:|---:|
| 5 | `0x05` | 40 | 4.0 px |
| 4 | `0x0A` | 80 | 8.0 px |
| 3 | `0x0C` | 96 | 9.6 px |
| 2 | `0x0F` | 120 | 12.0 px |
| 1 | `0x14` | 160 | 16.0 px |
| 0 | `0xFF` | 240/400（场景依赖） | 约 24/40 px 或场景专用值 |

在 `0x1bcea`（`0x1be1e` 起）里，对当前点与上一参考点的距离 `d`：

* `d < T`：**不更新输出坐标**（手指在小范围内移动会被吃掉，防抖/死区）。
* `T <= d <= 5T`：按比例平滑混合；`T` 越大，同样的移动量输出越小、越滞后。
* `d > 5T`（且辅助状态为 3）：直接采用原始坐标（快速跳动/大位移不被拖慢）。

所以：

* **raw 越小（如默认 `0x05`）→ 死区越小、响应越快、静止时更容易出现 1 LSB 抖动。**
* **raw 越大（如 `0x14`）→ 死区越大、坐标更稳、但慢速拖动和微调更粘/更滞后。**
* `0xFF` 是特殊“关闭显式值/走场景默认”路径，默认 T 反而很大（约 24/40 px 级别），
  并伴随下面的 12 帧门限，适合作为对照基线。

`0x1b8f4` 还在屏幕边缘方向动态缩小 T：当 T 相对边缘距离过大时，以 40（≈4 px）为
步长递减，最小 48（≈4.8 px），让边缘触控不会被大死区完全吃掉。某些全局标志下
`0x1b800`/`0x1ba1a` 会把 T 抬到至少 240/320。

### 3.2 辅助稳定器的帧门限与场景依赖

* `0x1b8f4`：当 `raw != 0xFF` 且 rate-mode 变量（`gp-5138`）为 0/1 时，辅助状态提升
  需要 **3 帧**；否则（包括 raw `0xFF` 或 rate-mode 2/3）需要 **12 帧**。
  rate-mode 查表值对应 120/144/270/60。
* 场景 mode `[0x124110] == 3` 时，raw 非 `0xFF` 的 T 会改为
  `(raw + 15) * 8`（例如 raw `0x05` 从 4 px 变成 16 px）；默认值也从 240 变 400。
* `0x1bb4e`：`raw != 0xFF` 时强制低速 gate 阈值 `s8=10, s1=64`；raw `0xFF` 时由
  场景/rate-mode 决定是 `10/64` 还是 `48/96`。
* 这些逻辑只在坐标后处理/辅助稳定器内生效，不改变 0x1cf90 主状态机的首帧 DOWN、
  候选帧确认、边缘 0x6dfc 过滤或活跃扫描超时。

## 4. 测试计划（待实机执行）

测试目标：验证上面的静态结论，并找出稳定且有收益的设置。注意先记录当前
`cat /proc/touchpanel/{smooth,sensitive}_level` 与 `touch_scene_para`。

### 4.1 先验证 smooth

1. 依次写 smooth index `0..5`，测同一慢速拖动/静止按住波形。
2. 静态预测：6 档完全一致，因为都等效于固定 40/180 或动态 config 40/180。
3. 若确实无差异，后续“关闭平滑”不能靠 `0x7F 0x0D`；需要另行实验 DLM config
   `0x114e54/0x114e55`（t0/t1）或修改平滑代码。

### 4.2 验证 sensitive

用 proc 写负 raw 值最直接（不改变 chosen index）：

```sh
# raw 值对照：5 / 10 / 12 / 15 / 20 / 255
echo -5   > /proc/touchpanel/sensitive_level
echo -10  > /proc/touchpanel/sensitive_level
echo -12  > /proc/touchpanel/sensitive_level
echo -15  > /proc/touchpanel/sensitive_level
echo -20  > /proc/touchpanel/sensitive_level
echo -255 > /proc/touchpanel/sensitive_level
```

测量项：

* **静止抖动**：按住不动，统计 `ABS_MT_POSITION` 变化次数/幅度；raw 越小应抖动越多。
* **死区**：同方向小步移动，记录输出开始跟手的位移；预期 `T ≈ 0.8 * raw` 显示 px。
* **拖动跟手/滞后**：固定速度慢拖和快速甩动，比较延迟和路径偏差；raw 越大越粘。
* **边缘**：边缘附近慢移，验证 T 的动态缩小是否抵消大 raw 的粘滞。
* **场景条件**：记录当前 `touch_scene_para`/rate mode；若进入 mode 3，预期 raw
  `0x05` 的死区会从约 4 px 变为约 16 px。
* 写回原 chosen index 或重启恢复；不要用长 `mon`，优先短窗口 `getevent`/采样。

### 4.3 候选结论（待实机确认）

* 默认/常用设置优先测试 raw `0x05`（index 5，当前最灵敏/最小死区）；
  若抖动明显，再试 raw `0x0A`、`0x0C`、`0x0F` 找折中。
* raw `0xFF` 作为“场景默认”对照，不是“最高灵敏度”。
* smooth 在当前 DLM 下预计没有可调空间；真正要调平滑窗口需改 DLM config
  `0x114e54`（t0）/`0x114e55`（t1）或固件代码。

## 5. 真正关闭坐标平滑（DLM 配置补丁）

`config`（DLM `0x114e38`，也是 `[gp-596]` 指向的地址）前 5 个字节是各后处理
阶段的使能位：

| DLM 地址 | config 偏移 | 当前值 | 控制 |
|---|---:|---:|---|
| `0x114e3a` | `+2` | `01` | `0x1bf18` 灵敏度/死区稳定器（`sensitive_level` 作用处） |
| `0x114e3b` | `+3` | `01` | `0x1b2f4` 自适应滑动平均平滑（`smooth_level` 作用处） |
| `0x114e3c` | `+4` | `01` | `0x1b48c` 指数混合/IIR 坐标平滑 |

把 `+3` 和 `+4` 清 0，即 `DLM 0x114e3b=00`、`DLM 0x114e3c=00`：

* 跳过 `0x1b2f4` 的自适应滑动平均（当前 2 到 6 个样本平均）；
* 跳过 `0x1b48c` 的指数混合（按 25% 到 100% 的系数混合新旧坐标）；
* 仍保留 `0x1bf18`（灵敏度稳定器）和主状态机，`sensitive_level` 仍可继续调节。

这是比“改 `smooth_level` 命令”更直接的关闭方式：`smooth_level` 命令只是
`0x1b2f4` 中速度阈值的选择器，不能关闭 `0x1b48c`，而设置该字节可以同时关掉两层
平滑。

临时运行时验证（设备连接后，先按规则 `irq_depth=0` 并在结束时恢复）：

```sh
nvt poke 0x114e3b 00 0 1
nvt poke 0x114e3c 00 0 1
```

恢复：`nvt poke 0x114e3b 01 0 1`、`nvt poke 0x114e3c 01 0 1`。

持久化 FAE（模块 v4.2，2026-12-30 已实机加载验证）：

* 改动：DLM `0x14e3b: 01->00`、`0x14e3c: 01->00`；
* `ILM CRC` 仍为 `0x32d850cc`，`DLM CRC` 变为 `0xcd100781`；
* 文件 CheckSum `0xfef8a2b5`，MD5 `e7e8893a017f4c7477b8f26cd550e895`；
* 加载后回读 `DLM 0x114e38 = 01 01 01 00 00 00 ...`；
* `R_ILM_CHECKSUM=0x32d850cc`，`R_DLM_CHECKSUM=0xcd100781`。
