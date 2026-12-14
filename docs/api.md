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
- 桌面用 wayland-client 与 wayland-protocols-wlr 直接绑定 [layer-shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1)。先提交空表面，等待 configure 并确认，再创建 Vulkan 呈现链。原生句柄只在桌面入口转换，GPU Surface 早于 Wayland 对象释放。未来多输出、定时器和 IPC 同时接入时评估 calloop 与 Smithay Client Toolkit。
- egui 允许在同一目标上附加一次 UI 绘制。对当前小菜单，接入成本主要是指针坐标和重绘。iced 与 Slint 可以在独立设置窗口阶段按输入法、键盘导航、无障碍、主题和 GPU 共用能力重新评估。当前没有 GTK、外部菜单程序或 WebView。ayagami-render 的依赖树含 winit，moeland 自己不启动 winit 事件循环。
- 桌面与网页分别显式要求 Vulkan、WebGPU。两端使用预乘透明度与 RGBA8/BGRA8 Unorm。WebGL2、软件渲染等后端需要单独的测试与选择入口。
- 参考 [Ayagami 的支持列表](https://github.com/AyagamiDev/ayagami#status) 和本地已锁定的版本。项目只接入了驱动和渲染器。物理还需接线，动作、表情、Pose 需要补充播放逻辑并实测。

## Rust 调用

已有 wgpu 渲染循环时可只依赖 `moeland-scene`。先用 `references(manifest_bytes)?` 获取有序路径，第一项是 MOC，后续是按索引排列的贴图。由调用方完成文件或网络 I/O。

```rust
use moeland_scene::{ModelData, Scene};

let mut scene = Scene::new(&device, &queue, ModelData {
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
- `mesh_bounds` 在绘制后返回当前姿势的近似矩形。原点在左上，单位为目标像素。遮罩与纹理透明度未参与此计算。
- `Viewer::new` 是包含呈现的便利入口。能力由宿主传入，`can_quit` 控制退出项，`builtin_menu` 控制内置 UI。调用 `draw(&mut controls)` 才提交并呈现。零尺寸、错误的模型引用、未知参数、缺失的渲染能力和取帧错误向上传递。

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

第四个参数为 true 可启用共享菜单。宿主把位置转换为 Canvas 缓冲区坐标，右键调用 `menu(x,y)`，移动、按下、释放分别调用 `pointer(x,y)`、`pointer(x,y,true)`、`pointer(x,y,false)`。滚轮调用 `scroll(up)`。输入和 `resize(width,height)` 后由宿主调用 `draw()`，允许一帧合并多次变更。`checkDevice()` 可在提交后检查已收到的设备丢失通知。示例以 CSS 像素作为缓冲区单位。

宿主应捕获初始化的 Promise 拒绝、方法抛出的 JS Error 和异步设备错误。示例切换模型时释放旧实例，加载失败后需重新选择。当前接口仍处于原型阶段。

## 下一步接口草案

| 需求 | 共享层 | 桌面 | 网页 |
|---|---|---|---|
| 时间推进 | `advance(dt)`，只接收经过校验的相对秒数 | 帧回调配合单调时钟 | 宿主传入 requestAnimationFrame 的时间差 |
| 动作与表情 | 可枚举的模型能力、带类型的命令与播放完成事件 | 菜单与未来的 IPC 都发相同命令 | 方法、事件与自定义 DOM |
| 隐藏与暂停 | 分开维护可见性与时间推进，复显时重设时间基准 | 空输入区域，保留菜单与恢复入口 | 宿主处理页面可见性 |
| 模型切换 | 成功构建后交换实例，丢弃过期加载结果 | 目录索引、后台读盘 | File、URL 或应用缓存 |
| 输入 | 规范化坐标和参数值，正 Y 表示向上 | 局部指针，合成器扩展按能力启用 | Canvas 指针与触屏 |
| 设备丢失 | 用可重新获取的源数据和参数快照重建 | 重创 Surface，保留命名空间 | 通知组件重建或提示用户 |

这些接口尚未实现。等第二个实际调用场景出现后再提取抽象。文件选择、退出进程、系统托盘、窗口定位及全局指针权限保留在宿主。
