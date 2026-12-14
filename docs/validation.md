# moeland 验证记录

## 静态画面与穿透

本机使用 RADV Vulkan，在 420 × 600、1 倍、默认姿势下逐个加载。2026-12-14 首次运行，921 份清单全部可读，921 个 GPU 场景创建成功，921 个首帧含非透明像素。逐像素比较 alpha > 20/255 的区域。误拦率按所有透明像素加权，漏点率按所有可见像素加权。

| 输入区域 | 透明处误拦 | 可见处漏点 | 平均矩形数 |
|---|---:|---:|---:|
| 网格包围框 | 26.845% | 0% | 41.8 |
| 每 2 × 2 逻辑像素采样一次 | 0.355% | 0.687% | 255.5 |

加载时间中位数 23.56 ms，P95 为 62.04 ms。校验程序为取得完整帧与掩码强制等待 GPU，中位数 0.297 ms，P95 为 0.406 ms，包含完整帧回读。桌面运行时只异步读取打包后的掩码，未完成时保留上一次结果。菜单单独加入输入区域。运动时会有更新延迟，细线和半透明边缘仍可能点不到。非空帧也不能证明模型与原游戏逐像素一致。

```bash
cargo build --release --locked --example audit
RAYON_NUM_THREADS=4 target/release/examples/audit /path/to/models/*/*.model3.json > target/gpu-audit.jsonl
```

## 输入与缩放

隔离 Sway 的 HEADLESS-1（1920 × 1440）和带界面的 Chromium（828 × 720、340 × 600）使用同一份测试立绘。1、1.25、1.5、2 倍下验证实际像素边界、拖动 190 × 80 逻辑像素、网页四角菜单及缩放。桌面脚本会控制虚拟指针，只能在测试合成器运行。

```bash
cargo build --locked
cargo build --locked --example drag-test
uv run --no-project --with pillow python scripts/smoke-wayland.py /path/to/model.model3.json
uv run --no-project --with playwright --with pillow python scripts/smoke-scale.py /path/to/model-directory
```

## 动画与资源

2026-12-14，AMD GPU、Mesa 26.3.1、RADV。加载动画包后重新跑 audit，921 份清单可读、921 份 GPU 加载、921 帧非空、921 份时间一致性通过。后者用同一动作与视线输入按 30 Hz 和 120 Hz 推进 2 秒，每 1/30 秒核对全部参数（容差 0.0001）与部件不透明度。905 份带物理。共 57,817 个动作入口、10,722 个表情入口、48 套衣装，包含重复引用。

以下曲线没有绑定目标，运行时在 warnings 中逐条报告。其余通道继续播放。

| 模型 | 动作文件 | 原因 |
|---|---|---|
| SetC Model0901、Model0902、Model0903、Model0904、Model0905、Model0906 | motions/02y.motion3.json | PartOpacity 指向不存在的 Part |
| Sample | motion/motion10.motion3.json | EyeBlink、LipSync 缺少对应参数组 |

对 Sample、SetC Model0804、SetA Model02-01、SetD Model05 (衣装 01) 逐个播放全部 12、63、87、50 个动作。每个动作取切换前、切换后首帧、中点、终点前一个时间步和终点后一个时间步。保留参数、部件与九宫格内 RGBA 变化超过 2 的像素数。四者分别有 18、17、4、16 个带裁剪的网格。212 个动作都检测到画面变化，包含程序驱动与物理的影响。无原作逐帧参考，不能由此推断动作曲线完全还原。详细日志留在本机 target/motions.jsonl。

```bash
MOELAND_AUDIT_MOTIONS=1 target/release/examples/audit /path/to/*.model3.json >target/motions.jsonl
cargo build --release --locked --example trace
target/release/examples/trace /path/to/model.model3.json >target/trace.jsonl
uv run --no-project --with playwright python scripts/smoke-playback.py /path/to/model-directory
```

同一视线轨迹在 60 Hz 采样 360 帧。0 秒看向 (0.9, 0.65)，0.5 秒反向，1 秒回正。SetC Model0804、上述 Model05 和 Model02-01 的原生与 WASM 最大参数绝对误差依次为 4.5e-7、5.8e-6、4.8e-6。验证重建后保留锁定参数和暂停、取消、过期请求、失败后继续使用、反复切换与三次挂载释放。七套衣装切换时逐一核对 ParamOutfit 及其他通道。

以 Model0804 的物理字典为准，振幅取全程峰峰值，稳定时间是回正后进入并持续保持在末帧值 ±1% 峰峰值以内的时间。数值为模型单位。

| 参数 | 位置 | 峰峰值 | 稳定时间 |
|---|---|---:|---:|
| ParamHairFront | 刘海 | 0.6580 | 2.000 s |
| ParamA | 衣摆 | 0.5601 | 1.483 s |
| ParamBustX | 身体横向 | 0.3688 | 1.883 s |
| ParamBustY | 身体纵向 | 0.2673 | 1.883 s |
