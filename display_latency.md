# 显示链路延时检查（OPD2413 / 144Hz）

状态：已完成测量，并已通过 Magisk overlay 模块
`magisk/nt36536_display_latency/` 持久化（v1.1；含开机 144Hz 锁定，
已在真机重启验证）。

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
service.sh
system/vendor/etc/display/advanced_sf_offsets.xml
```

安装到 `/data/adb/modules/nt36536_display_latency/` 后重启；Magisk 自动把
`system/vendor/...` overlay 到 `/vendor/...`。

> v1.1 新增 `service.sh`：开机完成后把 `peak/min_refresh_rate` 设为 144，
> 并通过 `service call SurfaceFlinger 1035 i32 6` 把活跃显示模式锁在
> 144Hz，重启后前 60 秒内重复确认，避免被 Scene/系统 VRR 服务改回 120Hz。
> 之前 `game_latency_fix` 的 settings 在重启后会被覆盖回 `peak=120/min=0`，
> 导致 144Hz 的 XML 条目根本没生效；锁定后实测开机即处于 mode id=6（144Hz）。

本机重启后核对（v1.1）：

* `/vendor/etc/display/advanced_sf_offsets.xml` MD5
  `375b03f8eb4874345064af82df75fadc`；
* 开机后 `mActiveSfDisplayMode` 直接为 id=6 / 144.00002Hz，
  `debugDisplayModeByBackdoorPid=service`；之后 ColorOS/Scene 会把
  `settings peak_refresh_rate/min_refresh_rate` 再改回 `120/0`，但
  SurfaceFlinger 的 backdoor 144Hz 锁定仍然保持，实测 `--latency`
  帧周期和 `mActiveSfDisplayMode` 都保持 144Hz；
* 144Hz 下 SF 采用优化值：
  `app phase=463889ns`, `SF phase=5763889ns`, `app duration=5.3ms`,
  `SF duration=1.180555ms`（内部值 `1180555ns`）。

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
`b624222df7041aa26ac1d24cfd3f5aa4`）；`service.sh` 的 144Hz 锁定也会一并失效，
系统回到默认 120Hz。

## 6. 进一步尝试（均为负结果/保持现状）

在 v1.0 XML 基础上继续尝试降低剩余延迟，结论如下：

- **SF/App 相位扫描**（144Hz，Arcaea，`1047` 运行时）：保持 App phase
  约 `0.08ms` 时，把 `SfDurationPercentage` 从 17% 依次降到 12/7/5/3/2/1%
  （同时用 `AppDuration = P - SF - 0.08ms` 维持 App 唤醒点）。在场景稳定、
  交替采样（每档 600+ 帧）时总延迟约 2.77~2.78 帧，各档差异 <0.02 帧
  （<0.1ms）；早期看到的小幅下降来自不同时间点游戏画面负载变化。也测试了
  `AppDuration` 只改小 App phase（同 SF 17%），无收益；把 `AppDuration`
  加到超过 `P - SF` 会产生负 app phase，被 SF 取模回绕到帧末（约 6.4ms），
  延迟反而变差。因此保留 XML 现有的 `17% / 5.3ms`。
- **GPU 最低频锁定 1.1GHz**：Arcaea 重载画面 GPU 停在 607MHz/82%，
  `gpu_busy` 在 1.1GHz 降到 ~65%；但 A/B 显示 ready 提前约 0.11 帧时
  present-ready 同步增加约 0.18 帧，present-desired 总延迟反而略差
  （2.806 vs 2.776 帧）；Phire 轻载无差异。GPU 提频只改变相位不减少
  总延迟，不加入模块。
- **CPU `performance` governor**：ready-des 增加约 0.2 帧，总延迟从
  2.78 帧恶化到 2.98 帧；保留 `walt`。
- **`sched_util_clamp_min` 1024 vs 0**：交替 A/B 无差异（2.77 帧），
  保持系统默认 1024。
- **`ro.surface_flinger.max_frame_buffer_acquired_buffers=2`（双缓冲）**：
  用临时 Magisk 模块改 prop 并重启验证；Arcaea 144Hz 下 ready 略提前
  （1.63 vs 1.72 帧）但 present-ready 变长（1.24 vs 1.06 帧），总延迟
  未下降（约 2.86 vs 2.77 帧），且有少量 present 间隔抖动。三缓冲没有
  额外增加一帧排队，已删除临时模块并恢复为 3。
- **开机 144Hz 锁定**（v1.1 `service.sh`）：重启后 ColorOS/Scene 把
  `peak_refresh_rate/min_refresh_rate` 改回 `120/0`，默认 120Hz 下
  `present-desired` 约 2.9 帧 × 8.33ms ≈ 24ms；v1.1 锁定 mode id=6 后
  为约 2.8~3.0 帧 × 6.94ms ≈ 19~20ms，实际收益约 4~5ms，并保证 tuned
  144Hz XML 条目始终生效。

最终 144Hz Arcaea 采样（v1.1 重启后）：`ready-des≈1.58~1.65帧`,
`present-ready≈1.31~1.32帧`, `present-des≈2.89~2.96帧 (20.1~20.6ms)`，
present 间隔稳定 1 帧（无明显 SF 掉帧）。剩余延迟仍主要是 video-mode
锁存等待 + 面板全屏扫描的固有时间，以及 App 自身的 144fps 渲染节拍。
