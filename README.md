# <img src="web/bunny.svg" width="44" alt=""> moeland

一个用 Rust 和 Ayagami 实现的 Live2D 模型查看器。桌面端运行在 Wayland layer-shell，网页端可嵌入已有的 Canvas。两端都支持透明渲染、滚轮缩放和内置右键菜单。

读取一份 `.model3.json` 及其引用的 MOC3 和贴图。两端支持平滑的指针跟踪、自动眨眼和呼吸。具体效果取决于模型提供的参数。支持动作、表情、互斥部件、物理与多衣装。桌面右击角色，网页点击「演出」，就能直接选择表情、动作和衣装。悬停看效果，移开撤销，单击应用。可以连续试搭，网页还可查看逐层参数。

[架构与 API](docs/api.md) · [实施计划与验收](docs/plan.md) · [界面设计](docs/design.md)

## 和角色互动

轻点头顶、脸颊或身体，角色会分别回应。鼠标在头顶来回轻扫两三次就能摸头，不用按键。连续点几次会先惊讶再生气，快速绕角色画两圈也有反应。拖动时身体会轻轻倾斜，松手后回弹。回应结束后会恢复你选的表情与衣装。

桌面右键进入「更多 → 互动设置」调节活跃程度，进入「自定义互动」给不同事件选择动作或表情。网页在「演出 → 互动设置」中调整。打开面板时仍然跟踪视线，暂时停止触摸反馈和待机动作。手动播放动作期间让角色专心完成演出。

## Wayland

需要 Rust 1.97+、pkg-config、libclang、PipeWire 1.2+ 和 Wayland 客户端开发库、Vulkan 驱动、中日文字体、Fontconfig 和支持 wl_output v4、wl_shm、wl_subcompositor、wlr-layer-shell、viewporter、fractional-scale 的合成器。在仓库根目录运行，传入一个可信的本地模型清单。

```bash
cargo run --locked -- "/path/to/models/Sample/Sample.model3.json"
```

模型初始显示在右下角，默认画布为 420 × 600 逻辑像素。模型可以放大到 10 倍，超出屏幕后可以拖动查看其他部位。透明图层覆盖整个输出，包括顶栏区域。合成器提供光标位置事件时，鼠标移入透明区域后角色仍会在当前显示器内跟随鼠标，点击继续穿透。按住左键拖动，滚轮缩放。打开菜单后滚轮浏览列表。拖动角色时面板跟随，拖动标题栏可单独调整面板位置，双击标题栏恢复自动排列。右键打开「模型」可浏览头像，悬停查看完整立绘，点击切换。底部可暂停和复位缩放，「更多」里可以选择显示器或退出。终端按 Ctrl+C 也可退出。图层不抢键盘焦点。输入区域合并异步 alpha 掩码与菜单区域。详见[验证记录](docs/validation.md)。

[桌面配置与控制命令](docs/desktop.md) 介绍模型库、托盘和多显示器。开启穿透或隐藏后可用 `moelandctl restore` 恢复。

### 记住上次选择

直接运行 `target/release/moeland` 会打开上次使用的人物，恢复这位角色的表情和衣装，并记住各显示器的位置、缩放和全局互动设置。用 `target/release/moeland --no-remember` 可按配置临时启动，跳过会话读写。[会话文件与恢复规则](docs/desktop.md#记住上次选择)

### OBS 透明人物源

首次启动时 OBS 输出默认关闭，之后记住上次手动设置。右击人物，进入「更多 → 桌面 → 开启 OBS 输出」。在装有 [obs-pwvideo](https://github.com/hoshinolina/obs-pwvideo) 的 OBS 中添加「PipeWire Video」，选择 `moeland`。也可运行 `target/release/moelandctl pipewire on`。桌面位置、缩放、菜单和未确认的预览不影响视频构图。[输出分辨率、帧率和控制命令](docs/desktop.md#obs-透明人物源)

## Web

```bash
rustup target add wasm32-unknown-unknown
./scripts/build-web.sh
python -m http.server 8080 --bind 127.0.0.1 --directory web
```

用支持 WebGPU 的浏览器访问 [本机预览](http://127.0.0.1:8080)。点击「打开模型文件夹」，选择只含一份清单的文件夹。模型由浏览器读取，示例页面没有上传接口。使用 localhost 或 HTTPS。没有 WebGPU 时页面会报错。

[调参台](http://127.0.0.1:8080/editor.html) 是一个独立的 DOM 示例。选择模型后可以搜索参数、查看上下限、用滑杆调整并恢复默认值。调参台关闭内置菜单，保持静态姿势。预览页与调参台各自读取用户选择的目录。

构建脚本从 Cargo.lock 获取 wasm-bindgen 的版本，在构建目录安装匹配的 CLI，并输出 `web/pkg/` 下的 JS、WASM 和 TypeScript 声明。网页使用原生 ES 模块，开发时无需 Node。另可用 `./scripts/package-web.sh` 通过 tsc 检查类型并用 npm 打包至 `target/dist/`。项目不附带模型，请只打开可信资源。异常 MOC3 仍有可能触发上游解析器的 panic。

## 检查

```bash
cargo fmt --all --check
cargo test --workspace --locked
cargo run --locked -p moeland-scene --example check-poses -- /path/to/models/*/*.moc3
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --locked -p moeland-web --target wasm32-unknown-unknown -- -D warnings
./scripts/build-web.sh
uv run --no-project --with playwright --with pillow python scripts/smoke-web.py /path/to/model-folder
```

`check-poses` 直接读取 MOC3，检查参数 ID、默认值与范围，并逐个采样 45 次，每步 0.1 秒。该测试不加载贴图，不检查视觉效果。

浏览器测试使用有图形界面的 Chromium，可用 `--chromium` 指定路径，按需传入 `--flag=…`。使用轮廓清晰、右下角有空白的立绘。测试检查合成后的实际像素、菜单差异、放大与缩小、窄屏重绘以及控制台错误。测试命令加上 `--parameter ParamAngleX` 可用第二个 Canvas 验证无菜单嵌入、手动覆盖、暂停、独立释放和调参台复位，请选择该参数在 20 时有明显变化的模型。uv 仅用于测试。

## 参考

- [Ayagami](https://github.com/AyagamiDev/ayagami) 提供模型驱动与渲染。使用 crates.io 发布的依赖，不需要 Cubism SDK。
