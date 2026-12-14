# Wayland 桌面使用

先在仓库根目录运行 `cargo build --locked --release --bins`。启动和控制对应 `target/release/moeland`、`target/release/moelandctl`。两者不依赖 GTK。默认只索引传入清单的所在目录及其子目录。要访问全部本地模型，在 `$XDG_CONFIG_HOME/moeland/config.toml`（通常是 `~/.config/moeland/config.toml`）指定模型库。路径使用绝对路径，TOML 不展开环境变量。

```toml
library = "/path/to/models"
model = "/path/to/models/Sample/Sample.model3.json"
paused = false
locked = false
tray = false
# output = "OUTPUT-NAME"
# font = "/path/to/cjk.ttf"
```

命令行参数优先于 model。配置文件可省略。使用 tray 时需要会话 D-Bus 与 StatusNotifierWatcher。托盘左键恢复显示、解除穿透并将越界的画布移回工作区，菜单也能操作播放和可见性。字体默认通过 fc-match 选取，指定文件时使用第一张字体。启动检查中文菜单与日文样例的字形。配置、索引或加载错误会显示原因。

## 缩放、拖动与点击穿透

滚轮和菜单使用相同的缩放档位。100% 以上，桌面按比例扩大子表面、GPU 缓冲区和点击区域，菜单保持原有字号。缩放以角色画布中心为基准。默认贴边放大时画布向工作区内扩展。若已手动拖出边界，缩放时允许画布在对应方向继续越界。达到可用尺寸上限后继续向上滚动不会累积档位，反向一格即可缩小。100% 以下仅缩小镜头，保留菜单所需的画布空间。moelandctl status 中的 logical 为画布逻辑尺寸，buffer 为实际渲染尺寸。网页嵌入时仍由宿主决定 Canvas 的大小。

鼠标悬停在角色上时显示张开的手，按住左键拖动时变成握拳。右键菜单里的按钮和可选项显示指向手势，标题与空白处显示普通箭头。移到透明区域后由下方的应用接管光标。光标使用合成器的主题与大小。若合成器没有提供 `wp_cursor_shape_manager_v1`，启动时会提示无法设置光标样式，拖动和菜单仍可使用。

左键按住角色，可以把一部分拖出工作区的任意一边或角落。松手后透明区域恢复穿透。如果只剩透明留白或极窄的边缘，程序会根据实际可点击轮廓将角色稍微移回，方便再次抓取。右键菜单空间不足时，画布会临时往里挪，收起菜单后恢复原位。

`moelandctl status` 中的 `origin` 表示画布左上角相对工作区的位置，向左或向上越界时可以为负。用 `moelandctl restore` 可让画布回到工作区，缩放比例不变。跨屏时请在「更多」中选择「显示器」。

输入使用一个固定的透明 layer-shell 表面，由 viewporter 将单个透明像素铺到工作区。角色与菜单使用独立的 wl_subsurface，GPU 缓冲区仍为角色大小。按下时记录指针在角色内的偏移，移动时用工作区坐标减去该偏移。拖动期间临时接收整个工作区的指针事件，避免快速移动越过上一帧的轮廓而中断拖动。松手时同步更新子表面位置和父表面输入区域。

画布越界时，moeland 计算它与工作区的交集，将交集映射到完整 GPU 缓冲区的对应像素。用 wp_viewport 指定这个源矩形和可见尺寸，子表面本身始终位于工作区内。裁剪变化时，即使动画暂停，也会提交匹配的新画面。输入命中和视线跟踪仍使用完整画布的原点。

## 右键与终端

在带有 `Waifuland.Outfits` 和 `ParamOutfit` 的模型上，右键打开「更多 → 衣装」，选择搭配即可原地换装。「恢复默认」切回第一套。终端可用 `moelandctl commands` 查看当前清单中的衣装名称和 ID，使用 `moelandctl play outfit/1` 切换到第二套，使用 `moelandctl stop outfit` 恢复。

「更多」进入动作、表情、衣装、模型库、桌面和显示器。仅显示模型实际提供的演出分类。点左右箭头或滚动翻页，点返回回到上一层。模型名过长时省略尾部，终端搜索可看完整相对路径。切换模型会复位相机与播放。未启用托盘时仍可通过本机套接字恢复。

```bash
ctl=target/release/moelandctl
"$ctl" status
"$ctl" list 'Model02-01'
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
| restore / quit | 恢复显示、解锁并移回工作区，或退出进程 |

每个 XDG_RUNTIME_DIR 运行一个实例。使用私有目录中的 moeland.sock，客户端每次连接发送一行 JSON 字符串数组，如 `["play","motion/Idle/0","1"]`。服务端响应一行含 ok 或 error 的 JSON 对象。moelandctl 在失败时返回非零退出码。锁定或隐藏前会检查恢复套接字。路径和命令仅面向同一用户的本地应用。

每个实例使用一个活动输出。移屏时重建图层，保留姿势、参数锁定、缩放和时钟，在新屏右下角重新定位。热拔当前屏幕时，迁移到仍连接的首个输出，日志与 status.migration 记录原因。所有屏幕都断开时退出并报告错误。没有全局指针权限，开启穿透后无法继续局部跟踪。Surface 失效时先尝试重新配置，设备丢失或重新配置失败时重建一次查看器，连续失败会上报。
