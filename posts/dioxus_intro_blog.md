---
title: "Dioxus 入门实战指南"
date: "2026-04-04"
category: "Rust"
tags: ["Rust", "Dioxus ", "UI设计"]
description: "Rust小白也能写出炫酷桌面端？Dioxus 入门实战指南（以“财富物语”项目为例）"
---

# 🌟 Rust小白也能写出炫酷桌面端？Dioxus 入门实战指南

听到 Rust，很多人第一反应可能是“学习曲线陡峭”、“底层系统开发”。但如果我告诉你，只要懂一点点前端知识（React / HTML），你就能用 Rust 写出极具苹果风、动画流畅的桌面端软件呢？

今天我们就来揭秘神器 —— **[Dioxus](https://dioxuslabs.com/)**，并结合当前最新的实战项目 **“财富物语超级管控中心”**，为你献上一份小白也能看懂的 Dioxus 桌面端入门攻略！

---

## 🧐 第一步：Dioxus 是个啥？好用吗？

Dioxus 是一个 Rust 的跨平台 GUI 框架。它的核心设计理念极大程度地借鉴了 React：
- **声明式 UI**：只要你会写 HTML 标签，就能看得懂它的 `rsx!` 宏。
- **状态驱动**：改变了一处状态（Signal），界面就会自动重新渲染。
- **跨平台**：一套代码可以编译成 Web 页面，也可以打包成桌面端应用（Desktop）、甚至移动端（Mobile）。

在我们的实战项目“财富物语”中，我们使用的是 Dioxus 的 **桌面端（Desktop）** 模式。

---

## 🛠 第二步：起步！项目依赖配置

首先，我们需要在 `Cargo.toml` 中引入 Dioxus 和其他关键库：

```toml
[dependencies]
# 引入 Dioxus 核心及桌面端 Feature (当前项目使用 0.6 版本)
dioxus = { version = "0.6", features = ["desktop"] }
# 搭配 Tokio 处理异步任务（对，Rust 的异步也是必备的！）
tokio = { version = "1.43", features = ["full"] }
# 数据库：用于本地存储记账数据
sqlx = { version = "0.8", features = ["sqlite", "runtime-tokio"] }
```

> **💡 小贴士：** Dioxus 自带热更新机制（hot-reload），开发体验拉满，改完 UI 代码保存即可秒看效果，简直是效率神器！

---

## 🚀 第三步：程序入口，点火发射！

在桌面端应用中，我们需要对窗口进行一些配置，比如窗口大小、标题，甚至注入 CSS。在我们的项目 `src/main.rs` 中，入口代码长这样：

```rust
fn main() {
    // 1. 初始化数据库连接池 (结合 Tokio 异步执行)
    let rt = tokio::runtime::Runtime::new().unwrap();
    let pool = rt.block_on(async { db::init_pool().await });
    
    // 2. 配置桌面窗口
    let cfg = Config::new()
        .with_window(
            WindowBuilder::new()
                .with_title("财富物语超级管控中心")
                .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(1024.0, 768.0))
        )
        // 🔥 大杀器：直接注入 TailwindCSS 脚本，写样式就像写飞翔一样自由！
        .with_custom_head(r#"<script src="https://cdn.tailwindcss.com"></script>"#.to_string());

    // 3. 启动应用！并通过 with_context 将全局状态（数据库连接）传递下去
    LaunchBuilder::desktop()
        .with_cfg(cfg)
        .with_context(AppState { pool })
        .launch(App);
}
```

这里我们用了个偷懒又好用的招式：直接通过 `.with_custom_head` 引入 TailwindCSS 的 CDN，这样我们就能在 Rust 里直接写 `class: "text-red-500 font-bold"` 啦！

---

## 🎨 第四步：编写你的第一个组件 `App`

Dioxus 的视图部分是由 `rsx!` 宏组成的。如果之前写过 React JSX，下面这段代码你会非常亲切：

```rust
fn App() -> Element {
    // 定义一个类似 React useState 的状态：记录当前激活的侧边栏导航卡片
    let mut active_tab = use_signal(|| "dashboard".to_string());

    rsx! {
        div {
            class: "min-h-screen flex text-white bg-black",
            
            // 简单写一段导航栏
            nav {
                class: "w-64 p-4",
                button {
                    class: if active_tab() == "dashboard" { "bg-blue-500" } else { "bg-transparent" },
                    // 点击事件！触发状态更新
                    onclick: move |_| active_tab.set("dashboard".to_string()),
                    "大盘管控"
                }
            }

            // 根据状态渲染不同页面
            main {
                class: "flex-1 p-8",
                if active_tab() == "dashboard" {
                    Dashboard {} // 渲染自定义组件
                } else if active_tab() == "expenses" {
                    Expenses {} // 渲染记账组件
                }
            }
        }
    }
}
```

**重点解析：**
1. **`use_signal`**: Dioxus 0.5+ 开始推荐使用的信号机制。用来保存需要跟随 UI 更新的状态。
2. **`move |_|`**: 闭包语法，用于捕获外部变量进行事件处理。

---

## 🧠 第五步：进阶！异步数据获取与组件拆分

除了简单的页面切换，真正实用的 Desktop App 需要展示数据，这就涉及到“异步请求数据”的操作了。Dioxus 提供了 `use_resource` 来专门处理异步逻辑。

带大家看看我们的 `Dashboard` 组件是如何从数据库加载总花费数据的：

```rust
#[component] // ← 声明这是个复用组件的宏
fn Dashboard() -> Element {
    // 1. 拿到 main 函数中注入的数据库连接池！跨层级传值神器
    let state = use_context::<AppState>();
    
    // 2. 异步获取数据（资源）
    let total_expenses = use_resource(move || {
        let pool = state.pool.clone();
        async move {
            // 这里执行异步的 SQL 查询
            let row: Result<(f64,), sqlx::Error> = sqlx::query_as("SELECT SUM(amount) FROM expenses").fetch_one(&pool).await;
            row.map(|r| r.0).unwrap_or(0.0)
        }
    });

    rsx! {
        div { class: "p-6",
            h2 { "全盘概览" }
            // 3. 处理不同状态的数据加载
            match total_expenses.read_unchecked().as_ref() {
                Some(val) => rsx! { p { "历史总支出：¥{val:.2}" } }, // 成功加载
                None => rsx! { p { "加载中..." } } // 加载中动画
            }
        }
    }
}
```

---

## ⚡️ 第六步：事件响应与执行异步任务（Spawn）

在“记账列表（Expenses）”页面，由于需要用户输入金额并保存，我们需要用到按钮点击事件。而且“保存到数据库”是一个异步的操作，不能阻塞主线程，要怎么处理呢？

```rust
#[component]
fn Expenses() -> Element {
    let state = use_context::<AppState>();
    // 受控表单输入组件绑定状态
    let mut amount = use_signal(|| "".to_string());
    
    let submit_action = move |pool: sqlx::SqlitePool| {
        let amt_val = amount().parse::<f64>().unwrap_or(0.0);
        
        // 🔥 使用 spawn 启动一个后台异步任务！
        spawn(async move {
            let _ = sqlx::query("INSERT INTO expenses (amount) VALUES (?)")
                .bind(amt_val)
                .execute(&pool).await;
            
            // 数据重制
            amount.set("".to_string());
        });
    };

    rsx! {
        input { 
            value: "{amount}",
            // 用户输入时，同步修改状态
            oninput: move |e| amount.set(e.value().clone())
        }
        button { 
            onclick: move |_| submit_action(state.pool.clone()),
            "记录一笔！"
        }
    }
}
```

这就是在 Dioxus 中进行用户交互交互的标准范式：
- 为 Input 元素提供 `value`，并监听 `oninput` 改变 `Signal` 的状态。
- 在 `onclick` 等事件闭包中，通过由 Dioxus 提供的 `spawn()` 开启不阻塞 UI 渲染的异步工作协程。

---

## 📖 总结：为什么小白也该学点 Dioxus？

“财富物语”项目仅用了几百行 Rust 代码，就基于原生 Webview + TailwindCSS 构建出了媲美苹果原生、设计感极强的界面。核心优势就是：

1. **上手极快**：只要有一定的前端基础，套用 React 思想转 Dioxus 非常丝滑。
2. **脱离 Electron 魔爪**：它基于操作系统的原生 WebView 引擎（如 macOS 下的 WkWebView，Windows 的 WebView2），内存占用极小。
3. **Rust 的严谨+高性能背书**：享受模式匹配、没有空指针恐惧的后端/数据库全栈开发一条龙。

勇敢地尝试一下吧！无论是想用一门语言统一前后端全栈，还是快速开发一个轻量级跨平台小工具，Dioxus 无疑是 Rust 宇宙中最亮眼的那颗星。🌟
