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
