# 最高灵敏度 + 关闭平滑 测试方法

目标固件参数（NT36536）：

| 参数 | 含义 | 写入值 |
|---|---|---|
| `sensitive_level` | 触控灵敏度/判定阈值，越高越灵敏 | `0xFF` (255，最高) |
| `smooth_level` | 坐标平滑/防抖等级，0 为关闭平滑 | `0x00` (0，关闭) |

驱动把这两项翻译成扩展 host command：

- `sensitive_level` → `0x7F 0x0C <value>`
- `smooth_level` → `0x7F 0x0D <value>`

> 注意：这两个参数只影响灵敏度阈值和坐标平滑，不是采样率开关。静止手指能否切到 2 倍频仍取决于坐标是否变化。

## 方法 A：raw SPI 直接写固件（推荐，不需要关 SELinux）

先确保设备已连接并已推送 `nvt`：

```powershell
adb -s <serial> push target/aarch64-linux-android/release/nvt /data/local/tmp/nvt
adb -s <serial> shell chmod 755 /data/local/tmp/nvt
```

执行（一条命令包含两条参数）：

```powershell
adb -s <serial> shell 'su -c "/data/local/tmp/nvt /proc/NVTSPI w:ff2612 w:507f0cff s:40 q:50ff00 w:507f0d00 s:40 q:50ff00"'
```

正常输出：

```text
W ff2612 ret=0
W 507f0cff ret=0
R 50 00 0c ret=0
W 507f0d00 ret=0
R 50 00 0d ret=0
```

解释：

- `w:ff2612`：把固件页切到 `EVENT_BUF_ADDR = 0x130900`
- `w:507f0cff`：`0x50` host command、`0x7F` 扩展命令、`0x0C` = sensitive_level、`0xFF` = 255
- `w:507f0d00`：`0x7F` 扩展命令、`0x0D` = smooth_level、`0x00` = 关闭平滑
- 回读 `R 50 00 0c` / `R 50 00 0d`：状态字节 `00` 表示固件已接收

### 只改其中一项

```powershell
# 只开最高灵敏度
adb -s <serial> shell 'su -c "/data/local/tmp/nvt /proc/NVTSPI w:ff2612 w:507f0cff s:40 q:50ff00"'

# 只关平滑
adb -s <serial> shell 'su -c "/data/local/tmp/nvt /proc/NVTSPI w:ff2612 w:507f0d00 s:40 q:50ff00"'
```

### 恢复默认

重启会由驱动重新下发默认值；也可以手动写回驱动默认组合（`sensitive=255`, `smooth=255`）：

```powershell
adb -s <serial> shell 'su -c "/data/local/tmp/nvt /proc/NVTSPI w:ff2612 w:507f0dff s:40 q:50ff00 w:507f0cff s:40 q:50ff00"'
```

或者直接重启设备（面板上电时驱动会重新加载固件并下发初始化参数）。

## 方法 B：通过 /proc 节点写（效果相同，需要 root + permissive 或对应 SELinux 权限）

```powershell
adb -s <serial> shell 'su -c "setenforce 0; echo 255 > /proc/touchpanel/sensitive_level; echo 0 > /proc/touchpanel/smooth_level; setenforce 1"'
```

用 `cat /proc/touchpanel/sensitive_level` 和 `cat /proc/touchpanel/smooth_level` 可以看驱动侧的软件值；但 raw SPI 直接写不会更新这两个 proc 的软件值，只能通过重启或 proc 写入来同步。

## 测试建议

1. 写入后用 `getevent -tt /dev/input/event4` 抓静止按住时的 `SYN_REPORT` 间隔，观察是否还是 8.33ms（120Hz）或 6.94ms（144Hz）的 idle 节拍。
2. 重点感受触摸是否更跟手、边缘轻触是否更容易触发、静止时是否有坐标抖动/误触。
3. 若手感变差或出现跳点，执行上面的“恢复默认”或重启即可。
