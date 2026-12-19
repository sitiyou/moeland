# 架构与 API

## 谁拥有一帧

浏览器可能在一个页面同时显示多个模型，宿主已经拥有路由、组件、资源权限和渲染时钟。Wayland 应用自己维护图层、指针和合成器连接。两端共享最小的绘制接口，分别控制生命周期。

| 模块 | 负责 | 边界 |
|---|---|---|
| `moeland-scene` | 清单引用、MOC3、纹理、参数、相机、透明绘制和几何范围 | 接收字节与 wgpu 对象。调用方持有纹理和命令编码器 |
| `moeland-viewer` | 自带查看器的 GPU 初始化、Surface、缩放、可选 egui 菜单和提交 | 接收宿主传入的 Surface、尺寸和能力。没有事件循环 |
| `moeland` | Wayland 连接、layer-shell、磁盘文件、区域和退出 | 唯一需要 Wayland 句柄的模块 |
| `moeland-web` | wasm-bindgen 导出、Canvas 与 JS 类型转换 | JS 决定何时加载、绘制和释放 |
| `web/` | 参考页面、文件选择、DOM 控件、事件和尺寸观察 | 可替换为自己的前端 |

### 技术取舍

- 使用 Rust 2024 和 Cargo workspace。锁定 Ayagami 与 ayagami-render 0.2.0、egui 与 egui-wgpu 0.35.0。两条渲染路径使用同一个 wgpu 29 设备。升级时先查 `cargo tree -d`，再跑两端测试。
- 桌面用 wayland-client 与 wayland-protocols-wlr 直接绑定 [layer-shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1)。先提交空表面，等待 configure 并确认，再创建 Vulkan 呈现链。原生句柄只在桌面入口转换，GPU Surface 早于 Wayland 对象释放。用 rustix 的 poll 同时等待 Wayland 连接与 Unix socket。
- egui 允许在同一目标上附加一次 UI 绘制。对当前小菜单，接入成本主要是指针坐标和重绘。iced 与 Slint 可以在独立设置窗口阶段按输入法、键盘导航、无障碍、主题和 GPU 共用能力重新评估。当前没有 GTK、外部菜单程序或 WebView。ayagami-render 的依赖树含 winit，moeland 自己不启动 winit 事件循环。
- 桌面要求 Vulkan。网页用 `Moeland.create` 显式选择 WebGPU，或以相同参数调用 `Moeland.createWebGL` 选择 WebGL 2。两者均使用 RGBA8/BGRA8 Unorm，WebGL 2 使用画布上下文的透明度设置。创建失败会向调用方报错，不会自动切换后端。切换时请换用新画布。
- 参考 [Ayagami 的支持列表](https://github.com/AyagamiDev/ayagami#status) 和本地已锁定的版本。驱动、渲染与物理由 Ayagami 提供，动作、表情和部件混合在 scene 层实现。

## Rust 调用

已有 wgpu 渲染循环时可只依赖 `moeland-scene`。先用 `references(manifest_bytes)?` 获取有序路径，第一项是 MOC，后续是按索引排列的贴图。由调用方完成文件或网络 I/O。

```rust
use moeland_scene::{ModelData, Scene};

let mut scene = Scene::new(&device, &queue, ModelData {
    bundle: None, // 只加载几何与贴图
    moc: &moc_bytes,
    textures: &texture_files,
})?;

// 每帧可批量设置参数。模型不存在的参数会报错。
scene.set_parameter("ParamAngleX", 12.0)?;
scene.encode(&mut encoder, &target_texture, 1.0)?;
queue.submit([encoder.finish()]);
```

- `Scene::new` 同步解码并上传。源字节只借用到该调用返回。创建、编码和提交需使用同一设备与队列。
- `encode` 清空指定的单采样颜色目标，写入透明背景与模型。若有其他图层，先绘制到独立纹理，再合成。带遮罩的预处理可能通过队列更新资源。一次编码后应先提交再复用同一 Scene。
- `encode_camera` 接受自定义 `Camera`。`extent` 表示完整画布的宽高各为渲染目标的多少倍，`offset` 表示画布中心相对目标中心的位移，以目标宽高为单位，向右、向下为正。两轴共用一个等比缩放因子。
- `mesh_bounds` 在绘制后返回当前姿势的近似矩形。原点在左上，单位为目标像素。遮罩与纹理透明度未参与此计算。
- `Viewer::new` 是包含呈现的便利入口。能力由宿主传入，`can_quit` 控制退出项，`builtin_menu` 控制内置 UI。调用 `draw(&mut controls)` 提交并呈现。宿主自行控制镜头时可调用 `draw_with_camera(&mut controls, Some(camera))`。零尺寸、错误的模型引用、未知参数、缺失的渲染能力和取帧错误向上传递。

## 网页嵌入

```js
import init, { Moeland, references } from "./pkg/moeland_web.js";

await init();
// read 由宿主实现，接收经过校验的相对路径并返回 Promise<Uint8Array>。
const [moc, ...textures] = await Promise.all(references(manifestBytes).map(name => read(name)));
const player = await Moeland.create(canvas, moc, textures, false);
player.draw();

// 自定义 DOM 按钮或滑杆处理器中调用
player.setParameter("ParamAngleX", 12);
player.draw();

// 组件卸载时先取消回调和监听，再释放实例
player.free();
```

第四个参数为 true 可启用共享菜单。宿主把位置转换为 Canvas 局部 CSS 像素坐标，右键调用 `menu(x,y)`，移动、按下、释放分别调用 `pointer(x,y)`、`pointer(x,y,true)`、`pointer(x,y,false)`。滚轮调用 `scroll(up)`。输入和 `resize(width,height,devicePixelRatio)` 后由宿主调用 `draw()`，允许一帧合并多次变更。`checkDevice()` 可在提交后检查已收到的设备丢失通知。尺寸使用逻辑像素，缓冲区按比例取整。用 modelPoint(x,y) 反算模型坐标。

宿主应捕获初始化的 Promise 拒绝、方法抛出的 JS Error 和异步设备错误。示例通过 modelHost 取消过期请求，在同一个设备上成功创建新场景后才替换旧模型。设备丢失时可重建实例并恢复锁定参数与暂停状态。当前接口仍处于原型阶段。

## 参数、时间与输入

| Rust | JS | 语义 |
|---|---|---|
| `scene.pose().parameters()` | `player.parameters()` | 按模型顺序返回 id、min、max、default、value、pinned。JS 得到独立快照 |
| `scene.set_parameter(id, value)` | `player.setParameter(id, value)` | 锁定一个参数，自动变化跳过它。未知 ID、非有限值、超范围输入均报错，不更改原值 |
| `scene.pose_mut().reset_parameter(id)` | `player.resetParameter(id)` | 解除锁定并恢复默认值，下一次推进时可再次自动变化 |
| `pose.look_at(x, y)` | `player.lookAt(x, y)` | 目标位于 [-1,1]，右上为正，(0,0) 回正 |
| `pose.set_paused(true)` | `player.paused = true` | 冻结时间和自动参数，仍可手动编辑及缩放 |
| `pose.advance(dt)` | `player.advance(dt)` | 接收非负有限秒数。每次最多推进 0.1 秒。返回自动参数是否改变 |
| `pose.needs_tick()` | `player.needsTick` | 宿主是否还需安排时间回调 |
| `pose.elapsed()` | `player.elapsed` | 本实例累计推进的秒数 |

网页可用 `preview(id)` 预览演出，调用 `preview()` 取消。返回值表示预览是否改变。用 `choose(id)` 应用选择并结束预览，`clearChoice(kind)` 恢复该分类的默认状态。点选使用优先级 1。应用或清除后需要 `draw()`。`selected` 返回已选命令 ID，不含预览。预览和主姿势共用贴图和曲线，分别维护时间、播放与物理状态。`needsTick` 和 `advance(seconds)` 同时考虑两者，主姿势暂停期间预览仍可播放，`elapsed` 与 `parameters()` 始终反映主姿势。

调用者持有时钟。Wayland 使用单调时钟与 wl_surface.frame，网页使用 requestAnimationFrame。暂停或隐藏后重新建立时间基准。调用 `advance` 不会自动提交 GPU 帧，手动修改、尺寸变化和菜单输入仍需调用 `draw`。自动参数不变时无需重画。若只需 CPU 采样，可通过 `Pose::from_model` 从 Ayagami 模型创建独立姿势，见 [check-poses](../crates/scene/examples/check-poses.rs)。

- 宿主把向下为正的像素 Y 转为向上为正的视线。桌面端使用当前显示器的光标位置，按输出缩放换算为逻辑坐标。视线以角色画布中心为原点，在画布外仍随指针移动。只有局部坐标时，指针离开输入区后保持最后的视线目标。桌面菜单和网页演出面板同时响应操作和视线跟踪。网页示例在指针离开整个预览区时回正。Rust 宿主调用 `Scene::look_at` 可同时更新主姿势和临时预览。头部使用对应方向可用范围的 65%，身体 25%，眼球使用完整范围，以指数平滑减小跳变。
- 自动驱动识别 ParamAngleX/Y、ParamBodyAngleX/Y、ParamEyeBallX/Y、ParamEyeOpen、ParamEyeLOpen、ParamEyeROpen 和 ParamBreath。眨眼在当前睁眼幅度与 0 之间插值，保留用零和负值表示的闭眼或特殊表情。呼吸和眨眼是程序生成的周期变化。
- [预览页](../web/app.js) 展示时间推进与内置菜单，[调参台](../web/editor.js) 展示纯 DOM 控制。后者不推进时间，便于独立观察单个参数。

## 模型资源与播放

`companions(manifestBytes)` 返回去重、排序后的 physics3、motion3、exp3、pose3 和可选的 MoelandInteraction 引用。Rust 的 ModelData.bundle 接收以清单为首项、后续按该顺序排列的字节数组。JS 的 create 第五个参数和 replace 第三个参数接受同样的数组。仅使用 MOC 和贴图时省略此项。缺文件、格式错误、非法路径、非法物理顶点或不支持的物理通道会拒绝载入。未绑定的动作或表情目标通过 warnings() 报告。

```js
const { moc, textures, bundle } = await readModel(files);
const player = await Moeland.create(canvas, moc, textures, false, bundle);
const action = player.commands().find(c => c.kind === "motion");
if (action) player.play(action.id, 1);
// 在宿主的时钟中调用 advance 和 draw
player.stop("motion");
```

- 命令 ID 按清单组和索引生成，作用域为同一清单。motion/Emote/0、expression/0、outfit/0 分别选择一个动作、表情、衣装。播放优先级为无符号整数，同层低优先级请求返回错误，等优先级允许中断。动作重播从头开始，表情重复选择保持当前混合。stop 接受 motion、expression 和 outfit。
- 时间按 1/120 秒累计采样，处理顺序为跟踪和周期动画、动作、表情和衣装、临时互动、物理、手动锁定。锁定参数也参与物理输入。parameters() 的 layers 记录各层处理后的值。网页「演出」面板可查看。互动可使用已有动作或按参数生成。未实现语音或游戏脚本。
- 动作支持线性、三次贝塞尔、阶梯与反向阶梯，按曲线、清单、文件、默认 0.2 秒的顺序选择过渡时长。循环遵循 Meta.Loop。表情支持 Add、Multiply、Overwrite。静态表情对眼球、头部和身体 X/Y 的 Overwrite 值作为视线回正时的姿势。跟踪从这个值向当前方向的参数边界插值，然后按原有的淡入权重混合。眼睛开合的正值也参与自动眨眼。Add 和 Multiply 已作用于实时值，只计算一次。动作曲线仍按原有规则采样。互斥部件采用先隐后显的近似过渡，Link 同步。衣装直接选取整数档位，避免从 0 切到 3 时经过中间服装。
- 物理采用 Ayagami compatible 模式，输入支持 X、Angle，输出支持 Angle。参数执行结果、误差和缺失绑定见[验证记录](validation.md)。

## 互动接口

桌面和网页示例默认开启。独立嵌入时用 Rust 的 `Pose::enable_interactions` 或下列 JS 接口显式开启。以同一个种子和相同的输入序列可复现行为。调参台不启用。

```js
player.enableInteractions({ activity: 2, idle: true, touch: true,
  stroke: true, drag: true, gaze: true }, 42);
player.lookAtPixel(x, y);
player.contact("hover", x, y);
player.contact("tap", x, y);
player.bindReaction("happy", "expression/0");
player.bindReaction("happy");
```

- 坐标以画布左上角为原点，单位为 CSS 像素。`press` 用于按下时检查命中，`hover` 表示无按键移动。移动超过阈值后传入 `contact("drag", dx, dy)`，这里使用增量。未拖动时松开触发 `tap`。结束手势发送 `release`，离开画布发送 `leave`。调用 `resetPosition()` 居中。自定义菜单打开或关闭时调用 `interactionPanel(open)`，每次操作后按需唤醒时钟并重绘。
- `reaction` 表示临时回应，`parameters()` 增加 `layers.interaction`。切换网页模型时重设绑定，网页示例不将绑定写入磁盘。
- `FileReferences.MoelandInteraction` 引用 JSON 对象。`labels` 将命令 ID 映射到原始名称或中日双语标签。`reactions` 将[事件名](desktop.md#互动设置)映射到非空的动作或表情 ID 数组。`eyes` 列出参与眼部定位的参数 ID。文件一经声明就必须提供，路径与其他资源采用相同的校验。无声明时支持原生头、脸、身体命中区和对应 Tap 动作组，也可直接用参数产生回应。
- 优先使用已声明的命中网格，其余位置按当前姿势的眼部网格估算头顶与脸颊。无可用眼部网格时按完整可见网格的比例估计。桌面先经过透明度输入区域，网页使用三角形，纹理透明边缘可能有误差。
- 开启自然待机时，若 `motion/Idle/0` 声明循环播放，Moeland 会持续采样其中以 `ParamIdle` 开头的参数曲线。耳朵、尾巴等独立部件可用这类专用参数。视线、呼吸和部件透明度仍由原有逻辑控制。关闭待机、打开面板或手动播放动作时暂停采样。
- 临时回应只驱动脸部、头部、身体等相关参数，避免舞台平移、衣装和部件开关。普通回应最长 3 秒，待机片段最长 6 秒，循环片段也只采样一次。绑定完整长动作时只会看到其中一段。手动演出仍可完整播放。
