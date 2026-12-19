# moeland 验证记录

## 运行检查

本文以代号表示各次测试所用的模型。示例中的模型库、清单和设备路径需要替换为自己的路径。仓库不含测试素材，像素和指针测试依赖模型的构图及参数。涉及虚拟指针的测试只在隔离的合成器中运行。

```bash
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --locked -p moeland-web --target wasm32-unknown-unknown -- -D warnings
cargo run --locked -p moeland-scene --example check-poses -- /path/to/models/*/*.moc3
./scripts/build-web.sh
uv run --no-project --with playwright --with pillow python scripts/smoke-web.py /path/to/model-folder
```

`check-poses` 检查参数 ID、默认值与范围，逐个采样 45 次，每步 0.1 秒。它不加载贴图，也不检查视觉效果。

浏览器测试使用有图形界面的 Chromium，可用 `--chromium` 指定路径，用 `--flag=…` 传递启动参数。选择轮廓清晰、右下角有留白的立绘。若模型的 ParamAngleX 设为 20 后有明显变化，可加 `--parameter ParamAngleX` 检查第二个 Canvas、参数覆盖、暂停、独立释放和调参台复位。

构建脚本依据 Cargo.lock 安装匹配的 wasm-bindgen CLI，将 JS、WASM 和类型声明输出到 `web/pkg/`。开发时无需 Node。运行 `./scripts/package-web.sh` 会通过 tsc 检查类型并用 npm 打包至 `target/dist/`。

## 桌面会话

传入模型库和库内的两份清单。第一个角色需要至少四套衣装、一个表情和可点击的画布中心。第二个角色需要至少六套衣装、40 个表情和一个动作。

使用私有的运行、配置和状态目录，在 1280 × 900 Sway 下交替加载 Model01 和 Model04。通过真实菜单选择衣装后，在另一套衣装的悬停预览中退出。重启检查已确认的衣装、每人独立的表情、部分越界的位置、缩放和互动选项。另检查恢复默认、动作与隐藏状态不跨进程、显式路径优先、临时模式不写会话、旧 ID 标签不符时拒绝载入并保留当前场景。下方 PipeWire 测试覆盖初始关闭、三次重启分别恢复开、关、开，以及服务断开后保留选择。

```bash
cargo build --release --locked --bins
scripts/sway-test.sh python scripts/smoke-session.py target/release/moeland /path/to/models A/A.model3.json B/B.model3.json
```

## PipeWire 与 OBS

2026-12-15 在隔离的 Sway、PipeWire 1.6.12 和 WirePlumber 会话中，用 libobs 33.0.3 加载 obs-pwvideo 0.2.4，读取插件在 OBS 图形线程渲染的 RGBA 像素。测试检查服务不可用时的报错、菜单开关、透明和半透明区域、暂停、悬停试装、确认换装、缩放、部分越界、隐藏恢复、重连、重载、断开后停止出帧和服务退出。另用实际桌面会话的 SetB Model04 模型验证同一插件能订阅并取得带透明度的人物画面。

测试需要 C 编译器、libobs、OpenGL 与 Wayland 开发库、PipeWire、WirePlumber 和 obs-pwvideo。插件位置可通过 `OBS_PWVIDEO_MODULE` 和 `OBS_PWVIDEO_DATA` 指定。用例会主动测试缺少服务和服务断开，两次预期的 PipeWire 报错都会出现在日志中。

```bash
cargo build --release --locked --bins
scripts/sway-test.sh python scripts/smoke-pipewire.py target/release/moeland "/path/to/models/A/A.model3.json"
```

## 按人物合并后的模型库

三组测试素材的 347 份独立导出合并为 28 个人物。SetA 有 13 人、97 个衣装和姿势组合，SetB 有 9 人、39 个组合，SetC 有 6 人、25 个组合。加上 SetD 的 46 人和 Sample，当次共 75 份清单。75 份均通过 Vulkan 非空首帧和时间步长一致性检查。SetC 的 Model09 仍有原始动作 02y 的 Part 引用警告，Sample 的原始动作警告不变。

隔离双输出 Sway 下运行 `scripts/smoke-desktop.py`，验证 75 项索引，逐项切换 Model05、Model06、Model02、Model03、Model07 和 Model08 的 82 个档位，再恢复默认。另在桌面确认两套衣装能原地切换。

### 桌面模型库预览

传入含多页预览的模型库和库内一份清单。起始角色应有表情、动作、衣装三个分类，且在画布上部中心可点击。

2026-12-15 在隔离的 1280 × 900 Sway 输出上，经软链接索引并逐个加载上述 75 个模型。暂停主角色后打开「模型」，逐行滚动检查每张预览有内容，比较相邻两屏重叠的三张卡片，验证悬停、当前项定位、刷新和点击切换。首次浏览生成 75 张 PNG，约 3.9 MiB。再次浏览后逐文件比对，大小和修改时间均保持不变。另验证大小写混合搜索、重载和无效 ID 报错后保持选中。截图在 `target/library-demo.png`。

```bash
cargo build --release --locked --bins
scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-library.py --binary target/release/moeland /path/to/models A/A.model3.json
```

### 首次合并 SetD

2026-12-14 将 SetD 的拆分版替换为 46 个人物目录，每人一个模型，共 158 套立绘搭配。保留其他 348 份模型。合并后再次运行下方 audit，394 份清单均通过加载、非空首帧和时间一致性检查。以下 921 份清单的记录对应合并前的模型库。

隔离双输出 Sway 中，桌面脚本验证 Model05 和 Model06 各只有一份可检索的清单，逐项播放 15 套和 22 套衣装并检查 `ParamOutfit`，再恢复默认。单独在桌面切换 Model06 的 `outfit/19`，确认浴衣的裙摆和脚部可见。编号随清单里的衣装顺序变化。

## 静态画面与穿透

本机使用 RADV Vulkan，在 420 × 600、1 倍、默认姿势下逐个加载。2026-12-14 首次运行，921 份清单全部可读，921 个 GPU 场景创建成功，921 个首帧含非透明像素。逐像素比较 alpha > 20/255 的区域。误拦率按所有透明像素加权，漏点率按所有可见像素加权。

| 输入区域 | 透明处误拦 | 可见处漏点 | 平均矩形数 |
|---|---:|---:|---:|
| 网格包围框 | 26.845% | 0% | 41.8 |
| 每 2 × 2 逻辑像素采样一次 | 0.355% | 0.687% | 255.5 |

加载时间中位数 23.56 ms，P95 为 62.04 ms。校验程序为取得完整帧与掩码强制等待 GPU，中位数 0.297 ms，P95 为 0.406 ms，包含完整帧回读。未启用视频输出时，桌面输入检测只异步读取打包后的掩码，未完成时保留上一次结果。菜单单独加入输入区域。运动时会有更新延迟，细线和半透明边缘仍可能点不到。非空帧也不能证明模型与原游戏逐像素一致。

```bash
cargo build --release --locked --example audit
RAYON_NUM_THREADS=4 target/release/examples/audit /path/to/models/*/*.model3.json > target/gpu-audit.jsonl
```

## 输入与缩放

2026-12-15 扩展 `drag-test` 和 `scripts/smoke-wayland.py`，在 1920 × 1440 的隔离 Sway 上验证 100%、125%、150%、200% 四档。通过虚拟指针拖动标题栏，检查人物坐标不变。拖动角色时核对面板跟随、贴边、松手后再次抓取和手动偏移恢复。双击标题栏恢复自动排列，跨屏幕中心拖动时只在松手后换侧。最后操作缩放与关闭按钮，验证重新测量和点击位置。

隔离 Sway 的 HEADLESS-1（1920 × 1440）和带界面的 Chromium（828 × 720、340 × 600）使用同一份测试立绘。1、1.25、1.5、2 倍下验证实际像素边界、拖动 190 × 80 逻辑像素、网页四角菜单及缩放。桌面脚本会控制虚拟指针，只能在测试合成器运行。

```bash
cargo build --locked
cargo build --locked --example drag-test
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-wayland.py /path/to/model.model3.json
uv run --no-project --with playwright --with pillow python scripts/smoke-scale.py /path/to/model-directory
```

### 演出面板

在 1280 × 1000 的隔离 Sway 上将 SetA Model01 放大到 161%，把画布左上角拖到 (−186, −16)。裙摆右缘位于 x = 344。按整张画布定位时面板左缘为 x = 498，改用可见轮廓后为 x = 360，间距从 154 缩至 16 个逻辑像素。`smoke-picker.py` 另检查面板位于人物左侧时的截图间距，允许掩码采样和半透明边缘造成少量误差，并检查预览期间面板坐标稳定。

使用 SetA Model02（24 个表情、89 个动作、10 套衣装）在隔离 Sway 验证暂停时悬停换装、移开后逐像素复原、点击保留选择、切换表情、按行滚动与重开后恢复动作列表位置。浏览器测试也检查暂停预览、恢复默认和窄屏面板避让。测试素材只在本机读取。

```bash
scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-picker.py /path/to/model.model3.json
```

### Hyprland 拖动回归

在隔离的 Hyprland 0.57.2（1280 × 720）里使用虚拟指针连续移动五次，每次向左 38、向上 16 个逻辑像素。原先移动输入图层后，后续事件中的局部坐标会变化，最终只移动了 76 × 32。改为固定输入表面后，角色原点从 (860, 120) 逐步移至 (670, 40)。增加反向、单步横移 300 像素和松手后继续移动指针的检查。暂停状态下，平移前后对应的 420 × 600 截图像素完全一致。Sway 的四档缩放还会测试松手后在透明处右击及在新位置点菜单。

在 Hyprland 和 Sway 中，依次将角色拖到工作区四角，在每个角松手后重新抓取同一位置，最后拖回起点。右下角测试将指针移至距底边 8 个逻辑像素处，右击打开菜单，点右上角关闭后检查角色位置保持不变。另有单元测试覆盖透明边距、跨边界缩放和极端拖动。

### 桌面光标

在隔离 Hyprland 上暂停 Sample，使用虚拟指针和 `grim -c` 检查悬停、按住、松开、菜单按钮、标题、子菜单与透明区域的光标。核对 Wayland 请求，进入角色时为 `grab`，拖动时为 `grabbing`，可点击项为 `pointer`，菜单其余区域为 `default`。离开图层后停止发送请求，重新进入后使用新的 `wl_pointer.enter` 序号。Sway 上核对相同的光标切换及锁定穿透后重新进入的请求。单元测试覆盖了暂停时菜单贴边打开、翻到子菜单及指针离开时的悬停状态。

### 越界时的画面比例

在隔离 Hyprland 中把暂停的 Sample 从右下角拖到 (430, 472)。1280 × 720 的工作区只剩 248 个逻辑像素能显示 420 × 600 的画布。旧版的坐标和点击检查都通过了，但截图显示整个人被压进这 248 行。改为显式裁剪后，这 248 行和原图上方对应区域逐像素一致。

`scripts/smoke-wayland.py` 用 `MOELAND_TEST_FRAMES` 指定临时目录，记录拖动前、四角、底边拖动中、松手和拖回原位的画面。对比暂停立绘的相同区域。整数倍要求像素完全一致。分数缩放允许相邻像素间的插值，统计超出 3 × 3 邻域颜色范围的误差，各通道平均误差须小于 0.5（满量程 255）。

### 桌面放大回归

在隔离 Sway 的 1920 × 1440 输出上暂停 Sample，逐档放大到 10 倍。完整画布达到 4200 × 6000，渲染缓冲区保持在 1920 × 1440 以内。继续放大两次后反向一格，缩放回到约 985%，逐档缩小到 100% 后位置和轮廓尺寸复原。再次放大至 10 倍，虚拟指针向右拖 120、向上拖 80 个逻辑像素，比较平移前后对应的 1600 × 1200 区域，各通道平均误差小于 0.001（满量程 255）。松手后重新抓取并拖回原处，像素完全一致。Chromium 也验证了上限、反向一格和回到 100%。

使用 SetA Model02 在 100%、125%、150%、200% 输出缩放下验证越界拖动与菜单点击。在 100% 下额外加入高 41 像素的顶栏，确认角色位置不变。

### 桌面视线跟踪

在 1280 × 900 的隔离 Sway 下选择 Model01 的「平常」表情。指针从 (200, 50) 移到 (1260, 830) 时，旧版的 `ParamEyeBallX` 跟踪层从 −0.956 变为 +0.902，最终值却保持为 0。修复后最终值也从 −0.956 变为 +0.902。`smoke-picker.py` 在该类模型上检查菜单内上下移动、移到透明区和关闭菜单后的眼球最终值。`smoke-web.py` 检查网页演出面板与画布上的视线变化，还从同一暂停姿势分别向左右预览，比较实际像素与取消后的画面。

另用 `trace` 检查 Model01 和 Model02 各 24 个表情、Sample 7 个表情。55 个表情的眼球和头部 X/Y 在正反两个方向均有变化。对有静态覆盖值的参数，检查回正后的朝向、眼睛开合、眉形与口型，并检查眨眼时保留零或负值的特殊眼型。

125% 缩放下，在隔离 Hyprland 0.57.2 测得逻辑坐标，Sway 则为缓冲区像素。自动校准通过同一个输入区域内的指针事件区分两者。在关闭物理、固定周期参数的测试模型上，静止一秒内角色提交计数不变，透明父表面的单像素更新使移到另一侧的鼠标能再次带动视线。

在隔离 Sway 中使用四档输出缩放，将指针从人物移到透明区，在透明区上下往返，确认 ParamAngleY 跟踪值随方向改变并复原。再从整个画布左侧移至屏幕左边缘，确认 ParamAngleX 仍继续变化。透明区右击无菜单，回到人物后右击可打开菜单。

在隔离 Hyprland 中，保持 1280 × 720 的全屏输入表面不变。限制输入区后，离开人物即收到 `wl_pointer.leave`。放开输入区则能收到整屏的 `wl_pointer.motion`，也会拦截下层点击。保留人物输入区并启用光标会话后，`leave` 之后继续收到 `position`。通过 Moeland 的 Wayland 请求日志确认仅创建输出源和光标会话，未请求图像会话或图像帧。另在 Sway 验证隐藏时销毁光标会话、显示时重建，以及 `local_gaze = true` 时不绑定捕获接口。

```bash
cargo build --locked --bins --example drag-test
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-wayland.py "/path/to/models/B/"*.model3.json
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-zoom.py "/path/to/models/Sample/Sample.model3.json"
```

## 动画与资源

2026-12-14，AMD GPU、Mesa 26.3.1、RADV。加载动画包后重新跑 audit，921 份清单可读、921 份 GPU 加载、921 帧非空、921 份时间一致性通过。后者用同一动作与视线输入按 30 Hz 和 120 Hz 推进 2 秒，每 1/30 秒核对全部参数（容差 0.0001）与部件不透明度。905 份带物理。共 57,817 个动作入口、10,722 个表情入口、48 套衣装，包含重复引用。

以下曲线没有绑定目标，运行时在 warnings 中逐条报告。其余通道继续播放。

| 模型 | 动作文件 | 原因 |
|---|---|---|
| SetC Model09 的六套衣装 | motions/02y.motion3.json | PartOpacity 指向不存在的 Part |
| Sample | motion/motion10.motion3.json | EyeBlink、LipSync 缺少对应参数组 |

对 Sample、SetC Model08-04、SetA Model02-01、SetD Model05 (衣装 01) 逐个播放全部 12、63、87、50 个动作。每个动作取切换前、切换后首帧、中点、终点前一个时间步和终点后一个时间步。保留参数、部件与九宫格内 RGBA 变化超过 2 的像素数。四者分别有 18、17、4、16 个带裁剪的网格。212 个动作都检测到画面变化，包含程序驱动与物理的影响。无原作逐帧参考，不能由此推断动作曲线完全还原。详细日志留在本机 target/motions.jsonl。

```bash
MOELAND_AUDIT_MOTIONS=1 target/release/examples/audit /path/to/*.model3.json >target/motions.jsonl
cargo build --release --locked --example trace
target/release/examples/trace /path/to/model.model3.json >target/trace.jsonl
uv run --no-project --with playwright python scripts/smoke-playback.py /path/to/model-directory
```

同一视线轨迹在 60 Hz 采样 360 帧。0 秒看向 (0.9, 0.65)，0.5 秒反向，1 秒回正。SetC Model08-04、上述 Model05 和 Model02-01 的原生与 WASM 最大参数绝对误差依次为 4.5e-7、5.8e-6、4.8e-6。验证重建后保留锁定参数和暂停、取消、过期请求、失败后继续使用、反复切换与三次挂载释放。七套衣装切换时逐一核对 ParamOutfit 及其他通道。

以 Model08-04 的物理字典为准，振幅取全程峰峰值，稳定时间是回正后进入并持续保持在末帧值 ±1% 峰峰值以内的时间。数值为模型单位。

| 参数 | 位置 | 峰峰值 | 稳定时间 |
|---|---|---:|---:|
| ParamHairFront | 刘海 | 0.6580 | 2.000 s |
| ParamA | 衣摆 | 0.5601 | 1.483 s |
| ParamBustX | 身体横向 | 0.3688 | 1.883 s |
| ParamBustY | 身体纵向 | 0.2673 | 1.883 s |

## 桌面与网页回归基线

同一台 AMD GPU，使用 SetA Model02-01，单张 4096 × 4096 RGBA 贴图，解码像素为 64 MiB。原生 release 在真实 Hyprland 上开启点击穿透。Chromium 159 在私有 Sway 上以带界面的 Wayland 模式运行，启用 WebGPU 与 Vulkan。测试时间为 2026-12-14。下表保留一次本地样本，未规定跨设备性能门槛。

| 指标 | Wayland Vulkan | Chromium WebGPU |
|---|---:|---:|
| 动画缓冲区 | 420 × 600 | 420 × 600 |
| 首帧 | 142.0 ms | 203.3 ms |
| 同模型重载 4 次 | 56.5–62.5 ms | 118.7–125.2 ms |
| 帧间隔 P50 / P95 / P99 | 9.87 / 10.33 / 10.66 ms | 16.4 / 16.6 / 17.3 ms |
| 空载与暂停时整卡功耗中位数 | 37 / 36 W | 36 / 34 W |
| 暂停时整卡已用显存相对增量 | 537.4 MiB | 113.3 MiB |

原生的首帧计到提交，重载计到成功交换场景，统计 190 个提交间隔。浏览器从本地文件选择开始计至绘制后两次 requestAnimationFrame，不含首次下载、WASM 初始化及浏览器启动，统计 90 个回调间隔。实际出图另以像素截图验证。两条路径的时钟和刷新率不同。

功耗取 12 个间隔 250 ms 的 hwmon 样本，显存为 mem_info_vram_used 两次读数之差。原生在四次重载后采样，浏览器在 742 × 531 的预览页首次载入后采样。驱动缓存、其他窗口与整卡功耗波动都计入，无法据此分离进程功耗或判定有无泄漏。原生进程 VmHWM 为 239,416 KiB。WASM 线性内存在加载前约 2.9 MiB，解码上传后高水位为 168.4 MiB，包含解析器、贴图副本和分配器保留空间，不含 JS 堆或显存。

构建产物 WASM 为 6,174,494 字节，gzip -9 后 2,159,625 字节，Brotli -q 9 后 1,818,079 字节。含类型与宿主的本地 npm 包约 2.2 MB。当前保留按需加载与同设备换场景。资源切换有百毫秒级开销，若用于高频切换，优先单独评估 Worker 解码。此轮性能测试未覆盖 WebGL 2。

## 功能复测

桌面私有双输出 Sway 实测 921 项索引、日文长名搜索、错误命令、刷新保留选择、隐藏时停钟、D-Bus StatusNotifierItem 激活恢复、切屏、热拔与新建输出、手动参数保持、七套衣装选择。测试通过独立的 StatusNotifierWatcher 注册托盘，并直接调用 Activate。真实桌面未修改现有托盘配置。桌面暂停期间 550 ms 的 wl_surface.frame 请求计数保持 167，恢复后增长至 222。

网页实测离屏停钟、复显首步为零、暂停停止提交、损坏 PNG 不替换旧场景、主动销毁 GPUDevice 后捕获设备错误并重建。桌面验证了真实图层重建与状态迁移，未对物理显卡注入故障。上游 MOC3 解析仍仅适用于可信模型。

```bash
cargo build --locked --bins --example drag-test
cargo build --release --locked --bins --examples
./scripts/package-web.sh
models="/path/to/models"
sample="$models/A"
# 在模型库路径后列出要逐一检查的衣装清单，第一个模型需支持 ParamAngleX。
MOELAND_OUTPUTS=2 scripts/sway-test.sh uv run --no-project --python 3.12 --with dbus-next python scripts/smoke-desktop.py --binary target/release/moeland "$models" A/A.model3.json B/B.model3.json
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-wayland.py "$sample"/*.model3.json
flags=(--flag=--ozone-platform=wayland --flag=--enable-unsafe-webgpu --flag=--enable-features=Vulkan --flag=--use-angle=vulkan --flag=--disable-vulkan-surface)
for suite in web scale playback; do
  scripts/sway-test.sh uv run --no-project --with playwright --with pillow python "scripts/smoke-$suite.py" "$sample" "${flags[@]}"
done
```

上面的浏览器开关仅用于本地隔离测试。桌面基线脚本会短暂显示当前模型并自动退出，先确认 DRM 路径与实际 GPU 对应。浏览器模式可在同一脚本后加 `--browser` 和测试开关。

```bash
python scripts/baseline.py "$sample" /sys/class/drm/cardN/device
```

## 直接互动

```bash
cargo build --locked --release --bins --example audit
MOELAND_AUDIT_INTERACTION=1 target/release/examples/audit /path/to/models/*/*.model3.json >target/interaction-audit.jsonl
scripts/sway-test.sh python scripts/smoke-interaction.py target/release/moeland "/path/to/models/A/A.model3.json"
```

前者按 10 像素间距采样初始画面中不透明的位置，对比 1 倍和 3 倍的网格命中，再比较相同时刻有无回应时的 GPU 渲染结果。数组依次为头顶、脸、身体。75 个本地模型均有三区样本，225 次回应在 0.4 秒时均产生像素差异，3.6 秒时互动参数与基础表情一致。这个测试不判断动作情绪是否贴合每位角色。

后者在独立 Sway 会话中检查连续点击、摸头时的眼睛与嘴型、参数锁定、选中表情和衣装恢复、暂停、菜单自定义及重载。仅在隔离桌面内运行。网页测试另检查画布点击、拖拽和居中。
