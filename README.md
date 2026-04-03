# BlogAnyWhere 🚀

BlogAnyWhere 是一个基于 Rust 构建的高性能、双轨制的极简博客托管与发布引擎。
只需要在一个 `posts/` 文件夹下编写你的 Markdown 文章，即可通过一套原生的代码，享受“动态服务器托管”与“完美静态化部署”双重超凡体验！

## ✨ 核心特性

- 🦀 **Rust/Axum 双轨制内核**：本地开发时它是一个完整的 `Axum` 高性能 Web 服务器；生产环境中，只需一条命令即可将其“脱水”降维，转换成无需任何后端服务的纯静态网站！
- 🖥️ **内置 TUI (终端 UI) 部署面板**：无需复杂的 CI/CD 配置，自带 `Ratatui` 开发的命令行可视化面板。一键扫描文章、打包转换、自动强制发布到 Github Pages 静态站点。
- 🍏 **Apple 级丝滑前端**：
  - CSS Sticky 视差层叠特效
  - 基于 `IntersectionObserver` 的平滑滚出（Slide Up）上滑动效
  - 玻璃拟态 (Glassmorphism) 全局导航面板
  - 支持夜间模式与动态分类 Tag
- 📝 **Markdown First**：原生支持在文章头部编写 YAML Frontmatter (`title`, `category`, `tags`, `description` 等)，零配置即刻生成你的专属网站元数据。

## 🛠️ 开始使用

### 1. 结构概览
```
/posts           # => 你的 Markdown 笔记库
/static          # => 自研的极速纯净前端
/src/main.rs     # => Axios 核心后端渲染器 (动态模式)
/src/bin/deploy_tui.rs  # => Ratatui 打包与 Git 部署面板
```

### 2. 动态极速预览模式
如果你在开发主题，或是撰写新文章，你可以选择使用开发服务端打开它。
```bash
cargo run --bin blog
```
打开 `http://localhost:3000` 即可实时预览全站，极速且优雅。

### 3. 一键静态编译 & 发布上线
当你想同步到 `Github Pages` 给所有人看时，运行：
```bash
cargo run --bin deploy_tui
```
然后在优美的 TUI 彩色交互面板中：
1. 回车生成静态 `dist/` 文件（附带自动生成的虚拟 API Json 结构）
2. 回车一键强制推送到你配置好的线上仓库！

## 🎨 关于定制
- 你可以在 `static/style.css` 修改全站的基础调色板（Css Vars）。
- 你可以在 `deploy_tui.rs` 中调整默认推流的 Github 地址。

## 💡 开源声明
自由分享，构建在开源巨人（Axum, Ratatui, Crossterm, Pulldown-cmark 等）之侧，欢迎 Fork！
