# 显示链路延时检查（OPD2413 / 144Hz）

状态：已完成测量，并已通过 Magisk overlay 模块
`magisk/nt36536_display_latency/` 持久化（v1.0，已在真机重启验证）。

## 1. 当前显示配置

- Actor/foreground test app: `moe.low.arc` (Arcaea), SurfaceView 全屏 3392x2400。
- Active mode: 144Hz (`mode 7`, vsync period `6,944,444 ns`)，分辨率 2400x3392
  （SurfaceFlinger 横向 3392x2400）。
- Panel: `XN242_P_D_A0024_vid`，CSOT NT36532，**DSI video mode + dual DSI + DSC**。
- 144Hz 模式时序（dmesg `dsi_display_set_mode`）：

  | 参数 | 值 |
  |---|---:|
  | hactive x vactive | 3392 x 2400 |
  | h_sync / h_front / h_back | 32 / 68 / 40 |
  | v_sync / v_front / v_back | 2 / 26 / 52 |
  | h_total / v_total | 3532 / 2480 |
  | fps | 144 |
  | clk_rate | 1,362,553,947 (报告值) |

  有效扫描 2400/2480 = 96.8% 帧周期，约 6.72ms；vblank 约 0.22ms。
- HWC/SDM 当前所有图层均为 SDE DEVICE overlay（Arcaea SurfaceView 被拆成 4 个
  pipe），没有 GPU client composition。
- HWC `TransferTime = 0us`，`PanelModeCaps=0x1`，`DynFPS=true`，当前 144Hz。
- DSI ESD 检查每 ~5.12s 一次，正常；未发现 DSI/SDE underrun 日志。

## 2. 关键发现：SurfaceFlinger 144Hz 工作周期配置异常

`/vendor/etc/display/advanced_sf_offsets.xml` 对 144Hz 的设置为：

```xml
<FpsOffsetMap fps="144" SfDurationPercentage="149" AppDuration="10333333"/>
```

在 6.944ms 帧周期下得到：

- `SfDuration = 149% * 6.944ms = 10.347ms`
- `AppDuration = 10.333ms`
- `dumpsys SurfaceFlinger` baseline：
  - `app phase = 152,777 ns`
  - `SF phase = -3,402,778 ns`
  - `app duration = 10,333,333 ns`
  - `SF duration = 10,347,222 ns`
  - `presentationDeadline = 11,347,222 ns`（大于一个帧周期）
  - `mWorkDuration=10.33ms`, `mReadyDuration=10.35ms`

这使 SF/App 相位顺序变差：App 的 buffer 经常晚于 SF 相位才就绪，从而多等一个
甚至多个 vsync。`service call SurfaceFlinger 1047` 可动态覆盖工作周期
（`minSfDuration, maxSfDuration, appDuration`，单位 ns），无需重启。

### 运行时对比（144Hz，未开 ftrace，Arcaea 前台）

用 `dumpsys SurfaceFlinger --latency "<SurfaceView layer>"` 统计
`desiredPresentTime / frameReadyTime / actualPresentTime`（actual 为 HWC present
fence，约等于扫描完成/释放时间，并不等于第一行像素点亮时间）：

| 配置 | ready - desired | actual - ready | actual - desired |
|---|---:|---:|---:|
| baseline (10.347/10.333ms) | 1.89 帧 (13.1ms) | 2.20 帧 (15.3ms) | **4.09 帧 (28.4ms)** |
| SF 5ms / App 7ms | 1.23 帧 | 2.13 帧 | 3.41 帧 |
| SF 3.5ms / App 7ms | 1.00 帧 | 2.20 帧 | 3.20 帧 |
| SF 2ms / App 4ms | 0.77 帧 | 2.13 帧 | 2.92 帧 |
| SF 1.2ms / App 5.3ms | 0.72~0.74 帧 | 2.0~2.03 帧 | **2.73~2.75 帧 (19.0ms)** |

`SF=1.2ms, App=5.3ms` 对应：
`app phase=444,444 ns`，`SF phase=5,744,444 ns`，`app duration=5.3ms`，
`SF duration=1.2ms`。相对 baseline，SF 帧呈现延迟减少约 **1.35 帧（~9.4ms）**。

运行时测试命令（仅当前 SurfaceFlinger 生命周期有效，重启/刷新率重建后会恢复）：

```sh
# 实验配置
service call SurfaceFlinger 1047 i64 1200000 i64 1200000 i64 5300000
# 恢复原始配置
service call SurfaceFlinger 1047 i64 10347222 i64 10347222 i64 10333333
```

## 3. 内核/显示控制器链路测量

用 ftrace `sde_evtlog`（`sde_encoder_phys_vid_vblank_irq`、`sde_crtc_commit_kickoff`、
`sde_fence_signal`）和 SF `--latency` 对齐时间戳（注意 ftrace 开启本身会给
Arcaea/SF 增加调度开销，使应用 ready 时间变差，但内核侧相位关系仍可读）：

- vblank 间隔稳定在 `0.998~1.003` 帧（144Hz，6.944ms），无丢帧节拍。
- SDE commit kickoff 每帧一次，约在对应 vblank 后 1.1~2.1ms。
- 典型链路（调优后的一次 ftrace）：
  - desired vsync T0；
  - buffer ready/manufacture fence：T0 + 0.92 帧；
  - SDE commit kickoff：T0 + 1.20 帧（ready 后约 2ms）；
  - 下一 vblank 锁存并开始扫描：T0 + ~2.0 帧；
  - HWC present fence：T0 + ~2.88 帧，稳定落在下一个 vblank 前约
    **0.84ms**（对应最后一个 active line 完成/释放，而不是第一行像素出现）。
- 从 buffer ready 到第一行可见像素约 **0.5~1.1 帧**（取决于是否赶上当前
  SF 相位；上面的 ftrace 运行因 tracing 开销偏慢，约 1.1 帧），到底部约再加一个
  扫描周期；`actualPresentTime` 比第一行像素晚约一个扫描周期。
- 因此内核/DPU 没有隐藏的 3~5 帧延迟；一帧左右是 video-mode 面板固有的
  锁存等待 + 全屏扫描时间。
- 面板是 LCD（不是 OLED），像素灰阶响应还会叠加数 ms，但通常小于一帧；
  DT 中没有可用于调整的响应/overdrive 参数。

## 4. 结论与下一步

1. 摄像机观察到的约 5 帧端到端延迟不是单一显示硬件延时。软件侧可测的
   SurfaceFlinger 帧延迟 baseline 就已经约 **4.1 帧**，再叠加触摸/应用输入
   处理和第一行像素到扫描位置/相机触发，才会接近 5 帧。
2. 显示链路的最大可调问题是 144Hz 的 `advanced_sf_offsets.xml`：
   SF duration 占 149% 帧周期，使 App/SF 相位错位。运行时改为
   `SF≈1.2ms, App≈5.3ms` 可以把“desired vsync -> present fence”从 ~4.1 帧
   降到 ~2.7 帧（~9.4ms）。
3. 已用 Magisk overlay 持久化，见下面第 5 节。`/vendor/etc/display/advanced_sf_offsets.xml`
   由模块 `magisk/nt36536_display_latency/system/vendor/etc/display/advanced_sf_offsets.xml`
   覆盖；`vendor.display.target.version=6`，XML 中 Device version 1..6 都写入同一套
   优化值。
4. 剩余 `ready -> present fence` 约 2 帧是 video-mode 的
   等待 vblank / 扫描完成时间，无法通过 `advanced_sf_offsets` 继续压缩；
   要进一步降低端到端延迟需要关注 App 输入→渲染、以及可能的扫描位置/行数
   设计（固定面板时序）。

## 5. Magisk overlay 实现与各刷新率档位

模块目录：`magisk/nt36536_display_latency/`

```text
module.prop
system/vendor/etc/display/advanced_sf_offsets.xml
```

安装到 `/data/adb/modules/nt36536_display_latency/` 后重启；Magisk 自动把
`system/vendor/...` overlay 到 `/vendor/...`。本机重启后核对：

* `/vendor/etc/display/advanced_sf_offsets.xml` MD5
  `375b03f8eb4874345064af82df75fadc`；
* 开机默认 120Hz 时 SF 已直接采用优化值：
  `app phase=466667ns`, `SF phase=7166667ns`, `app duration=6.7ms`,
  `SF duration=1.166ms`。

### 各模式优化参数

设计：App 在 vsync 后 `0.4~0.5ms` 唤醒，获得几乎整帧的预算；SF 在
vsync 前约 `1.2ms` 唤醒，在下次 vsync 前完成合成/提交。
`SfDurationPercentage` 是 XML 中的整数百分比，`AppDuration` 单位 ns。

| 刷新率 | SfDurationPercentage | SF duration | AppDuration | App phase | SF phase |
|---:|---:|---:|---:|---:|---:|
| 30Hz | 4% | 1,333,333ns | 31,500,000 | 500,000ns | 32,000,000ns |
| 48Hz | 6% | 1,250,000ns | 19,100,000 | 483,333ns | 19,583,333ns |
| 50Hz | 6% | 1,199,999ns | 18,300,000 | 500,001ns | 18,800,001ns |
| 60Hz | 7% | 1,166,666ns | 15,000,000 | 500,000ns | 15,500,000ns |
| 90Hz | 11% | 1,222,222ns | 9,400,000 | 488,889ns | 9,888,889ns |
| 120Hz | 14% | 1,166,666ns | 6,700,000 | 466,667ns | 7,166,667ns |
| 144Hz | 17% | 1,180,555ns | 5,300,000 | 463,889ns | 5,763,889ns |

XML 里同时为 20/24/40/180/240Hz 写了同样公式的 fallback 条目，并用
`service call SurfaceFlinger 1035 i32 <modeId>` 逐个切换 30/48/50/60/90/120/144Hz
验证了 SF 实际采用的相位与上表一致。

### 运行时各模式 SF 延迟（Arcaea 前台，XML 同参数）

用 `dumpsys SurfaceFlinger --latency` 测量的 median（帧数按各模式自身周期）：

| 模式 | ready - desired | present - ready | present - desired | present - desired (ms) |
|---|---:|---:|---:|---:|
| 30Hz | 0.15 帧 | 1.70 帧 | 1.85 帧 | ~61.6ms |
| 48Hz | 0.24 帧 | 2.62 帧 | 2.86 帧 | ~59.7ms |
| 50Hz | 0.25 帧 | 2.62 帧 | 2.87 帧 | ~57.5ms |
| 60Hz | 0.31 帧 | 2.61 帧 | 2.92 帧 | ~48.7ms |
| 90Hz | 0.47 帧 | 2.43 帧 | 2.90 帧 | ~32.3ms |
| 120Hz | 0.61 帧 | 2.29 帧 | 2.91 帧 | ~24.2ms |
| 144Hz | 0.74 帧 | 2.22 帧 | 2.95 帧 | ~20.5ms |

（144Hz 使用 `SF=1.2ms/App=5.3ms` 的另一轮运行时采样为 median 2.73 帧 /
~19.0ms；XML 17% 的四舍五入值为 1.1806ms，差异在噪声范围内。）

### 回退

```sh
rm -rf /data/adb/modules/nt36536_display_latency
reboot
```

或者创建 `/data/adb/modules/nt36536_display_latency/disable` 后重启（Magisk 禁用模块）。
恢复后 `/vendor/etc/display/advanced_sf_offsets.xml` 回到 stock 文件（MD5
`b624222df7041aa26ac1d24cfd3f5aa4`）。
