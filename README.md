# <img src="web/bunny.svg" width="44" alt=""> moeland

一个用 Rust 和 Ayagami 实现的 Live2D 模型查看器。桌面端运行在 Wayland layer-shell，网页端可嵌入已有的 Canvas。两端都支持透明渲染、滚轮缩放和内置右键菜单。

**当前是静态预览原型。** 它读取一份 `.model3.json` 及其引用的 MOC3 和贴图。可以通过 Rust 或 JS 设置模型参数。自动播放、物理、换装菜单、拖动和跨屏还在计划中。

[架构与 API](docs/api.md) · [实施计划与验收](docs/plan.md) · [界面设计](docs/design.md)

## Wayland

需要 Rust 1.97+、pkg-config、Wayland 客户端开发库、Vulkan 驱动和支持 wlr-layer-shell 的合成器。在仓库根目录运行，传入一个可信的本地模型清单。

```bash
cargo run --locked -- "/path/to/models/Sample/Sample.model3.json"
```

模型出现在右下角的 420 × 600 透明图层中。滚轮缩放，右键打开菜单，选择 **Fit model** 复位或 **Quit moeland** 退出。也可以在终端按 Ctrl+C。图层不抢键盘焦点。输入区域由可见网格的包围框与菜单区域合并，透明边缘可能挡住少量点击。

应用只读取指定目录中的相关文件。

## Web

```bash
rustup target add wasm32-unknown-unknown
./scripts/build-web.sh
python -m http.server 8080 --bind 127.0.0.1 --directory web
```

用支持 WebGPU 的浏览器访问 [本机预览](http://127.0.0.1:8080)。点击「打开模型文件夹」，选择只含一份清单的文件夹。模型由浏览器读取，示例页面没有上传接口。使用 localhost 或 HTTPS。没有 WebGPU 时页面会报错。

构建脚本从 Cargo.lock 获取 wasm-bindgen 的版本，在构建目录安装匹配的 CLI，并输出 `web/pkg/` 下的 JS、WASM 和 TypeScript 声明。网页使用原生 ES 模块，开发时无需 Node。项目不附带模型，请只打开可信资源。异常 MOC3 仍有可能触发上游解析器的 panic。

## 检查

```bash
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --locked -p moeland-web --target wasm32-unknown-unknown -- -D warnings
./scripts/build-web.sh
uv run --no-project --with playwright --with pillow python scripts/smoke-web.py /path/to/model-folder
```

浏览器测试使用有图形界面的 Chromium，可用 `--chromium` 指定路径，按需传入 `--flag=…`。使用轮廓清晰、右下角有空白的立绘。测试检查合成后的实际像素、菜单差异、放大与缩小、窄屏重绘以及控制台错误。测试命令加上 `--parameter ParamAngleX` 可用第二个 Canvas 验证无菜单嵌入、参数变化及独立释放，请选择该参数在 20 时有明显变化的模型。uv 仅用于测试。

## 参考

- [Ayagami](https://github.com/AyagamiDev/ayagami) 提供模型驱动与渲染。使用 crates.io 发布的依赖，不需要 Cubism SDK。
