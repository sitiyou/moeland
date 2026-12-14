# Wayland 桌面使用

先在仓库根目录运行 `cargo build --locked --release --bins`。启动和控制对应 `target/release/moeland`、`target/release/moelandctl`。两者不依赖 GTK。默认只索引传入清单的所在目录及其子目录。要访问全部本地模型，在 `$XDG_CONFIG_HOME/moeland/config.toml`（通常是 `~/.config/moeland/config.toml`）指定模型库。路径使用绝对路径，TOML 不展开环境变量。

```toml
library = "/path/to/models"
model = "/path/to/models/Sample/Sample.model3.json"
paused = false
locked = false
local_gaze = false
cursor_units = "auto"
tray = false
# output = "OUTPUT-NAME"
# font = "/path/to/cjk.ttf"
```

命令行参数优先于 model。配置文件可省略。使用 tray 时需要会话 D-Bus 与 StatusNotifierWatcher。托盘左键恢复显示、解除穿透并将越界的画布移回屏幕，菜单也能操作播放和可见性。字体默认通过 fc-match 选取，指定文件时使用第一张字体。启动检查中文菜单与日文样例的字形。配置、索引或加载错误会显示原因。

## 缩放、拖动与点击穿透

菜单关闭时滚轮缩放，菜单展开时滚轮浏览列表。滚轮缩放和面板底部的加减按钮使用相同档位，点百分比恢复 100%。每档放大约 10%，最高 10 倍。达到上限后反向一格立即缩小。放大以角色画布中心为基准，默认贴边时向屏幕内扩展。若已手动拖出边界，缩放时允许在对应方向继续越界。画布超过屏幕时，可以拖动查看其他部位。缩小到 100% 以下时只调整镜头。菜单保持原有字号。

鼠标悬停在角色上时显示张开的手，按住左键拖动时变成握拳。右键菜单里的按钮和可选项显示指向手势，标题与空白处显示普通箭头。移到透明区域后由下方的应用接管光标。光标使用合成器的主题与大小。若合成器没有提供 `wp_cursor_shape_manager_v1`，启动时会提示无法设置光标样式，拖动和菜单仍可使用。

左键按住角色，可以把一部分拖出屏幕的任意一边或角落。松手后透明区域恢复穿透。如果只剩透明留白或极窄的边缘，程序会根据实际可点击轮廓将角色稍微移回，方便再次抓取。右键面板优先放在角色旁边。左右空间都不足时面板会覆盖部分画面，角色位置保持不变。

`moelandctl restore` 可将越界的画布移回屏幕。超过屏幕尺寸的方向会重新居中，缩放比例不变。跨屏时请在「更多」中选择「显示器」。

输入使用固定的透明 layer-shell 表面。四边锚定，独占区设为 -1，由 viewporter 将单个透明像素铺满所选输出，包括顶栏等面板预留的区域。平时只有可见的人物轮廓和菜单接收指针事件。拖动期间临时接收整个输出的指针事件，松手时同步更新子表面位置和输入区域。

### 视线跟踪

默认使用 [Wayland 光标会话](https://wayland.app/protocols/ext-image-copy-capture-v1#ext_image_copy_capture_cursor_session_v1) 的 `position` 事件跟踪当前输出。鼠标移到透明区域后，角色仍会转头。此会话只用于视线，点击、拖动和菜单使用普通 `wl_pointer` 事件。Moeland 不请求屏幕或光标的图像帧，也不查询合成器 IPC。开启点击穿透后视线仍可跟踪，隐藏角色时停止光标会话。

`moelandctl status` 的 `gaze` 值可用于检查当前状态。

| 值 | 含义 |
| --- | --- |
| `output` | 已收到当前显示器的光标坐标 |
| `waiting` | 光标在其他显示器上，或会话尚未收到坐标 |
| `inactive` | 角色已隐藏，或当前没有指针设备 |
| `local` | 仅使用输入区域内的坐标，离开后保留最后的视线方向 |

合成器未提供光标会话所需的接口时，启动日志会提示只能局部跟踪。设置 `local_gaze = true` 可以主动限制为局部跟踪，程序将不绑定图像捕获相关接口。

默认的 `cursor_units = "auto"` 按缓冲区像素解释位置。在非 100% 缩放时，指针进入输入区域后，使用相符的局部指针事件校准坐标单位。若合成器发送逻辑坐标，在首次校准前视线可能有偏差。可指定 `"logical"` 或 `"pixels"` 固定单位。`moelandctl status` 的 `cursor_units` 显示当前判断，未绑定光标会话接口时为 `null`。

有些合成器只在显示器刷新时报告光标。模型可跟踪视线且持续 100 毫秒没有提交绘制时，Moeland 会在透明父表面标记一个逻辑像素需要更新。静止期间最多每秒十次，可能唤醒合成器，角色本身无需重绘。暂停、隐藏、打开菜单或禁用输出跟踪时停止这项刷新。

### 画布和渲染尺寸

角色与菜单共用一个子表面。GPU 缓冲区的宽高分别限制在输出尺寸内。放大超出屏幕时，投影矩阵按完整画布等比绘制，拖动时更新镜头偏移。若子表面仍有部分越界，`wp_viewport` 只显示对应的可见像素。暂停时拖动也会更新画面。

`moelandctl status` 中，`canvas` 和 `canvas_origin` 表示完整画布的尺寸和左上角位置，`logical` 和 `origin` 表示渲染视口的尺寸和位置。这些值以逻辑像素表示，原点在输出左上角，位置可以为负。`buffer` 是应用显示缩放后的实际渲染像素尺寸。

## 右键与终端

右击角色直接打开「表情」「动作」「衣装」面板，只列出模型提供的分类。每次最多显示 12 项，滚轮按行浏览，拖动右侧滚动条可快速跳转。点击后保持展开，深色按钮标出当前选择。关闭后重开会记住上次打开的演出分类和各分类的滚动位置。

在条目上停留 180 毫秒可在角色身上预览，移开便恢复原来的播放。单击应用该项，还在播放的预览动作会接着播。主画面暂停时也可预览，直接点选动作会取中间帧，点选表情会跳过淡入。各分类可以单独「恢复默认」。`moelandctl status` 中的 `selected` 只反映已确认的选择，`preview` 是临时预览的命令 ID，`menu` 是面板在输出上的逻辑坐标和尺寸 `[x, y, width, height]`。无预览或未展开时对应字段为 `null`。

在带有 `Waifuland.Outfits` 和 `ParamOutfit` 的模型上，右键打开「衣装」，选择搭配即可原地换装。「恢复默认」切回第一套。终端可用 `moelandctl commands` 查看当前清单中的衣装名称和 ID，使用 `moelandctl play outfit/1` 切换到第二套，使用 `moelandctl stop outfit` 恢复。

通过「更多」可进入模型库、桌面和显示器。滚轮滚动列表，点返回回到上一层。模型名过长时省略尾部，终端搜索可看完整相对路径。切换模型会复位相机与播放。未启用托盘时仍可通过本机套接字恢复。

```bash
ctl=target/release/moelandctl
"$ctl" status
"$ctl" list 'Model02'
"$ctl" load 'Sample/Sample.model3.json'
"$ctl" commands
"$ctl" play motion/Idle/0 1
"$ctl" stop motion
"$ctl" lock
"$ctl" hide
"$ctl" restore
```

| 命令 | 作用 |
|---|---|
| status / parameters / commands | 读取当前输出、资源提示、暂停与性能、逐层参数或可选命令 |
| list [关键词] / refresh | 搜索相对路径，或重新索引清单。当前模型仍存在时保持选中。刷新失败保留原索引 |
| load 相对路径 / reload | 选取列表中的完整 ID 或重载当前模型。新场景创建成功后交换 |
| outputs / output 名称 | 列出可用显示器或将当前角色移到指定输出 |
| play ID [优先级] / stop 类别 | 播放动作、表情、衣装或恢复默认。优先级默认 1 |
| set 参数 值 / reset 参数 | 手动锁定数值或解除锁定 |
| pause / resume | 暂停或恢复时钟 |
| show / hide / lock / unlock | 显隐、开启或关闭整个图层的输入穿透 |
| restore / quit | 恢复显示、解锁并移回屏幕，或退出进程 |

每个 XDG_RUNTIME_DIR 运行一个实例。使用私有目录中的 moeland.sock，客户端每次连接发送一行 JSON 字符串数组，如 `["play","motion/Idle/0","1"]`。服务端响应一行含 ok 或 error 的 JSON 对象。moelandctl 在失败时返回非零退出码。锁定或隐藏前会检查恢复套接字。路径和命令仅面向同一用户的本地应用。

每个实例使用一个活动输出。移屏时重建图层，保留姿势、参数锁定、缩放和时钟，在新屏右下角重新定位。热拔当前屏幕时，迁移到仍连接的首个输出，日志与 status.migration 记录原因。所有屏幕都断开时退出并报告错误。Surface 失效时先尝试重新配置，设备丢失或重新配置失败时重建一次查看器，连续失败会上报。
