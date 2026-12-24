# 桌面条

桌面条是一个小巧的原生 Windows 桌面工具。窗口无边框、置顶，用半透明玻璃样式贴在桌面上，用来处理当天的待办、日历和项目，不必在多个窗口之间来回切换。

当前版本：1.0.4

## 界面

下面是演示界面，主题为青玉。图中的待办、项目、电脑名和公告都是示例。

收起后的细栏：

![收起条](docs/screenshots/collapsed.png)

待办：

![待办](docs/screenshots/todos.png)

日历：

![日历](docs/screenshots/calendar.png)

项目：

![项目](docs/screenshots/projects.png)

互传：

![互传](docs/screenshots/transfer.png)

公告：

![公告](docs/screenshots/notice.png)

设置：

![设置](docs/screenshots/settings.png)

## 功能

- 待办：添加事项，记录进度，可完成、终止、失败或暂停。超期后按天数变色。
- 共享：把一条待办共享给勾选的已上线电脑。对方能看到这条待办和进度，也可以关闭共享。
- 日历：中文月历，显示农历、节日、放假和调休。双击日期可写下当天提醒。
- 项目：只列出主动关注的文件夹，可打开、备注、编辑或移除。
- 局域网互传：同一局域网内发现已打开桌面条的电脑，确认后发送文件或文件夹。
- 公告：每台电脑可以写自己的公告，并查看其他电脑的公告。

窗口可以收成一条细栏。列表超出窗口高度时，可以用滚轮滚动。设置里可以更换样式、调节透明度、设置休息提醒，以及打开或关闭开机自启动。

## 数据目录

数据保存在当前登录用户的目录中：

`desktop-bar\data`

也就是当前用户文件夹下的 `desktop-bar\data`。待办、项目关注、公告、窗口位置和样式都写在这里。换一个 Windows 账号使用时，会写到那个账号自己的目录。程序不会把这些数据上传到服务器。

## 编译

需要 Windows、Rust nightly，以及可用的 MinGW `windres`。

在仓库根目录运行：

```bat
build.bat
```

`build.bat` 使用当前用户环境中的 Cargo 和 MinGW，并按 Windows 7 可用的方式编译。成功后生成：

`target\x86_64-win7-windows-gnu\release\desktop-bar.exe`

脚本也会把这份程序复制到仓库根目录的 `desktop-bar.exe`。直接运行即可，不必安装。`start.bat` 会启动同一目录下的这个程序。

## 下载

发布页提供编译好的 `desktop-bar.exe`。下载后直接运行，不必安装。

发布页：https://github.com/wxd9199/desktop-bar/releases

## 许可证

MIT
