# 注意：0x114E78 修改方案失败（保留记录，勿使用）

## 结论

此前把 DLM `0x114E78` 从 `120` 改成 `6000`/`0x7FFF` 的方案是**错误的**。

* 修改后固件事件上报异常：触摸驱动持续打印
  `i2c/spi packet checksum not match` 与 `pen packet checksum not match`，
  事件缓冲区内容变成无效数据，系统完全收不到触控。
* 实验阶段观察到的 `0x1FB241/0x1FB256` 活动特征并不代表正常的“活动扫描档”，
  而是固件进入异常/循环状态的表现。
* 已移除 Magisk 模块并重启恢复原值 `120`。恢复后 `touch-00` 中断计数在无触摸时
  保持为 0 增量，`dmesg` 中 checksum mismatch 计数为 0。

## 教训

`0x114E78` 不是可随意增大的纯超时参数；它所在的参数结构体被固件事件/触摸
处理路径使用。不要再写入该地址。

## 恢复方法

若再次出现触控完全无反应、dmesg 刷 checksum mismatch：仅重启可能不会重新下载触控固件，eboot 后仍可能异常。可强制触控 IC 重新加载固件：cho 1 > /proc/touchpanel/tp_fw_update（需 root），数秒内触控即可恢复。
