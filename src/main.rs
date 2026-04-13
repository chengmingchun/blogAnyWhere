use axum::{
    extract::{Path as AxumPath, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use pulldown_cmark::{html, Options, Parser};
use ratatui::{
    backend::{Backend, CrosstermBackend},
    layout::{Alignment, Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Terminal,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{self, Stdout},
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::Duration,
};
use tower_http::{cors::CorsLayer, services::ServeDir};
use walkdir::WalkDir;

const DEFAULT_REPO: &str = "git@github.com:chengmingchun/chengmingchun.github.io.git";
const OUTPUT_DIR: &str = "dist";

// ─── Shared Data Structures ──────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PostMeta {
    slug: String,
    title: String,
    date: String,
    tags: Vec<String>,
    category: String,
    description: String,
    word_count: usize,
    read_minutes: usize,
}

#[derive(Debug, Serialize)]
struct CategoryInfo {
    name: String,
    count: usize,
}

#[derive(Debug, Clone)]
struct AppState {
    posts_dir: PathBuf,
}

// ─── TUI App State ──────────────────────────────────────────────────

enum AppPhase {
    Init,
    ServerRunning,
    Building,
    BuildComplete,
    Deploying,
    Done,
    Error(String),
}

struct App {
    phase: AppPhase,
    status_msg: String,
}

impl App {
    fn new() -> App {
        App {
            phase: AppPhase::Init,
            status_msg: format!("准备就绪。目标仓库: {}", DEFAULT_REPO),
        }
    }
}

// ─── Static/Shared Logic ──────────────────────────────────────────

fn parse_frontmatter(content: &str) -> (HashMap<String, String>, &str) {
    let mut meta = HashMap::new();
    if content.starts_with("---") {
        if let Some(end) = content[3..].find("---") {
            let fm = &content[3..end + 3];
            for line in fm.lines() {
                if let Some(pos) = line.find(':') {
                    let key = line[..pos].trim().to_string();
                    let val = line[pos + 1..].trim().trim_matches('"').to_string();
                    meta.insert(key, val);
                }
            }
            let body_start = end + 6;
            let body = if body_start < content.len() { &content[body_start..] } else { "" };
            return (meta, body);
        }
    }
    (meta, content)
}

fn parse_tags(raw: &str) -> Vec<String> {
    let cleaned = raw.trim_matches(|c| c == '[' || c == ']');
    cleaned
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn word_count(text: &str) -> usize {
    let chinese = text.chars().filter(|c| *c >= '\u{4e00}' && *c <= '\u{9fff}').count();
    let words = text.split_whitespace().count();
    chinese + words
}

fn scan_posts(posts_dir: &PathBuf) -> Vec<PostMeta> {
    let mut posts = Vec::new();
    for entry in WalkDir::new(posts_dir)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "md").unwrap_or(false))
    {
        let path = entry.path();
        let Ok(content) = std::fs::read_to_string(path) else { continue; };
        let (meta, body) = parse_frontmatter(&content);
        let rel = path.strip_prefix(posts_dir).unwrap_or(path);
        let slug = rel.with_extension("").to_string_lossy().replace('\\', "/");
        let title = meta.get("title").cloned().unwrap_or_else(|| slug.clone());
        let date = meta.get("date").cloned().unwrap_or_else(|| "2026-01-01".to_string());
        let category = meta.get("category").cloned().unwrap_or_else(|| {
            rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_else(|| "未分类".to_string())
        });
        let description = meta.get("description").cloned().unwrap_or_default();
        let tags = meta.get("tags").map(|t| parse_tags(t)).unwrap_or_default();
        let wc = word_count(body);
        let read_minutes = ((wc as f32 / 300.0).ceil() as usize).max(1);

        posts.push(PostMeta { slug, title, date, tags, category, description, word_count: wc, read_minutes });
    }
    posts.sort_by(|a, b| b.date.cmp(&a.date));
    posts
}

fn render_markdown(md: &str) -> String {
    let options = Options::all();
    let parser = Parser::new_ext(md, options);
    let mut html_output = String::new();
    html::push_html(&mut html_output, parser);
    html_output
}

fn copy_dir_all(src: impl AsRef<std::path::Path>, dst: impl AsRef<std::path::Path>) -> io::Result<()> {
    fs::create_dir_all(&dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(entry.path(), dst.as_ref().join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.as_ref().join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn wrap_post_html(meta: &PostMeta, body_html: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN" data-theme="dark">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{title} — Dev Blog</title>
  <meta name="description" content="{desc}" />
  <link href="https://fonts.googleapis.com/css2?family=Inter:wght@300;400;500;600;700&family=JetBrains+Mono:wght@400;500&display=swap" rel="stylesheet" />
  <link rel="stylesheet" href="/style.css" />
</head>
<body class="post-body">
  <div id="reading-progress"></div>
  <nav class="post-nav glass">
    <a href="/" class="back-btn"><span>←</span> 返回首页</a>
    <div class="post-nav-meta">
      <span class="category-badge" style="background: var(--cat-color)">{category}</span>
      <span class="read-time">☕ {read_min} 分钟阅读</span>
    </div>
  </nav>
  <div class="post-layout">
    <aside class="toc-sidebar" id="toc"><div class="toc-inner glass"><div class="toc-title">目录</div><nav id="toc-nav"></nav></div></aside>
    <article class="post-article">
      <header class="post-header">
        <div class="post-tags">{tags_html}</div>
        <h1 class="post-title">{title}</h1>
        <p class="post-desc">{desc}</p>
        <div class="post-info"><time>{date}</time><span>·</span><span>{word_count} 字</span><span>·</span><span>{read_min} 分钟阅读</span></div>
      </header>
      <div class="post-content markdown-body" id="post-content">{body}</div>
      <footer class="post-footer"><a href="/" class="btn-primary">← 返回文章列表</a></footer>
    </article>
  </div>
  <script src="/post.js"></script>
</body>
</html>"#,
        title = meta.title, desc = meta.description, category = meta.category, read_min = meta.read_minutes,
        tags_html = meta.tags.iter().map(|t| format!(r#"<span class="tag">#{t}</span>"#)).collect::<Vec<_>>().join(""),
        date = meta.date, word_count = meta.word_count, body = body_html,
    )
}

// ─── Axum Server Logic ──────────────────────────────────────────

async fn api_posts(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let posts = scan_posts(&state.posts_dir);
    Json(serde_json::json!({ "posts": posts }))
}

async fn api_categories(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let posts = scan_posts(&state.posts_dir);
    let mut map: HashMap<String, usize> = HashMap::new();
    for p in &posts { *map.entry(p.category.clone()).or_insert(0) += 1; }
    let mut cats: Vec<CategoryInfo> = map.into_iter().map(|(name, count)| CategoryInfo { name, count }).collect();
    cats.sort_by(|a, b| b.count.cmp(&a.count));
    Json(serde_json::json!({ "categories": cats }))
}

async fn api_post(State(state): State<Arc<AppState>>, AxumPath(slug): AxumPath<String>) -> Response {
    let slug_clean = slug.trim_start_matches('/').to_string();
    let file_path = state.posts_dir.join(format!("{}.md", slug_clean));
    let content = match std::fs::read_to_string(&file_path) {
        Ok(c) => c,
        Err(_) => return (StatusCode::NOT_FOUND, "文章未找到").into_response(),
    };
    let (fm, body) = parse_frontmatter(&content);
    let tags_raw = fm.get("tags").cloned().unwrap_or_default();
    let wc = word_count(body);
    let meta = PostMeta {
        slug: slug_clean, title: fm.get("title").cloned().unwrap_or_default(),
        date: fm.get("date").cloned().unwrap_or_default(), tags: parse_tags(&tags_raw),
        category: fm.get("category").cloned().unwrap_or_default(),
        description: fm.get("description").cloned().unwrap_or_default(),
        word_count: wc, read_minutes: ((wc as f32 / 300.0).ceil() as usize).max(1),
    };
    let html_body = render_markdown(body);
    let full_html = wrap_post_html(&meta, &html_body);
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], full_html).into_response()
}

async fn serve_post(State(state): State<Arc<AppState>>, AxumPath(slug): AxumPath<String>) -> Response {
    api_post(State(state), AxumPath(slug)).await
}

async fn run_axum_server() {
    let posts_dir = PathBuf::from("posts");
    if !posts_dir.exists() { std::fs::create_dir_all(&posts_dir).expect("无法创建 posts 目录"); }
    let state = Arc::new(AppState { posts_dir });
    let app = Router::new()
        .route("/api/posts", get(api_posts))
        .route("/api/posts/*slug", get(api_post))
        .route("/api/categories", get(api_categories))
        .route("/post/*slug", get(serve_post))
        .nest_service("/", ServeDir::new("static").fallback(ServeDir::new("static")))
        .layer(CorsLayer::permissive())
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.expect("无法绑定端口 3000");
    axum::serve(listener, app).await.unwrap();
}

// ─── TUI logic ──────────────────────────────────────────────────

fn build_static_site() -> Result<(), String> {
    let out_dir = PathBuf::from(OUTPUT_DIR);
    if out_dir.exists() { fs::remove_dir_all(&out_dir).map_err(|e| format!("无法清理 dist 目录: {}", e))?; }
    fs::create_dir_all(&out_dir).map_err(|e| format!("无法创建 dist 目录: {}", e))?;
    let static_dir = PathBuf::from("static");
    if static_dir.exists() { copy_dir_all(&static_dir, &out_dir).map_err(|e| format!("复制 static 资源失败: {}", e))?; }
    let posts_dir = PathBuf::from("posts");
    if posts_dir.exists() {
        let posts = scan_posts(&posts_dir);
        let api_dir = out_dir.join("api");
        fs::create_dir_all(&api_dir).unwrap();
        let posts_json = serde_json::json!({ "posts": posts }).to_string();
        fs::write(api_dir.join("posts"), posts_json).unwrap();
        let mut map: HashMap<String, usize> = HashMap::new();
        for p in &posts { *map.entry(p.category.clone()).or_insert(0) += 1; }
        let mut cats: Vec<CategoryInfo> = map.into_iter().map(|(name, count)| CategoryInfo { name, count }).collect();
        cats.sort_by(|a, b| b.count.cmp(&a.count));
        let cats_json = serde_json::json!({ "categories": cats }).to_string();
        fs::write(api_dir.join("categories"), cats_json).unwrap();
        for post in &posts {
            let src_md = posts_dir.join(format!("{}.md", post.slug));
            if let Ok(content) = fs::read_to_string(&src_md) {
                let (_, body) = parse_frontmatter(&content);
                let html_body = render_markdown(body);
                let full_html = wrap_post_html(post, &html_body);
                let post_out_dir = out_dir.join("post").join(&post.slug);
                fs::create_dir_all(&post_out_dir).map_err(|e| format!("创建文章目录失败: {}", e))?;
                fs::write(post_out_dir.join("index.html"), full_html).map_err(|e| format!("写入文章失败: {}", e))?;
            }
        }
    }
    fs::write(out_dir.join(".nojekyll"), "").unwrap();
    Ok(())
}

fn deploy_to_git() -> Result<(), String> {
    let out_dir = PathBuf::from(OUTPUT_DIR);
    if !out_dir.exists() { return Err("找不到 dist 目录，请先生成静态站点。".to_string()); }
    run_cmd("git", &["init"], &out_dir)?;
    run_cmd("git", &["checkout", "-B", "main"], &out_dir).unwrap_or(());
    run_cmd("git", &["add", "-A"], &out_dir)?;
    run_cmd("git", &["commit", "-m", "Deploy via TUI"], &out_dir)?;
    run_cmd("git", &["push", "-f", DEFAULT_REPO, "main"], &out_dir)?;
    Ok(())
}

fn run_cmd(cmd: &str, args: &[&str], curr_dir: &PathBuf) -> Result<(), String> {
    let output = Command::new(cmd).args(args).current_dir(curr_dir).output().map_err(|e| format!("运行命令 '{}' 失败: {}", cmd, e))?;
    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!("命令 '{}' 执行出错: {}", cmd, err_msg));
    }
    Ok(())
}

fn ui(f: &mut ratatui::Frame, app: &App) {
    let size = f.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([Constraint::Length(3), Constraint::Min(10), Constraint::Length(3)].as_ref())
        .split(size);

    let header_text = Line::from(vec![
        Span::styled("🚀 BlogAnyWhere ", Style::default().fg(Color::LightMagenta).add_modifier(Modifier::BOLD)),
        Span::styled(" 全栈控制面板", Style::default().fg(Color::LightCyan)),
    ]);
    let header = Paragraph::new(header_text)
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded));
    f.render_widget(header, chunks[0]);

    let (icon, color, status, details) = match &app.phase {
        AppPhase::Init => ("📌", Color::LightCyan, "系统就绪", "- 按 [s] 启动本地测试服务器 (Axum)\n- 按 [b] 将项目编译为独立静态网页\n- 按 [q] 退出程序"),
        AppPhase::ServerRunning => ("🌐", Color::LightGreen, "本地热更新服务运行中", "Axum 后端已启动在 http://localhost:3000\n\n- 按 [b] 热编译静态网页\n- 按 [q] 停止并退出"),
        AppPhase::Building => ("⏳", Color::Yellow, "打包构建中...", "正在扫描 Markdown 并编译带有独立路由的静态 HTML..."),
        AppPhase::BuildComplete => ("✅", Color::LightGreen, "静态网页构建完成", "静态网页现存于 dist 目录 📦\n\n- 按 [d] 一键发布到 Github Pages\n- 按 [q] 退出 (不发布)"),
        AppPhase::Deploying => ("🔥", Color::Yellow, "Git 部署中...", "正在执行 Git 提交流程，推送到在线仓库..."),
        AppPhase::Done => ("🎉", Color::LightGreen, "部署大成功！", "线上博客页面已同步更新。\n\n- 按 [q] 凯旋退出"),
        AppPhase::Error(msg) => ("❌", Color::LightRed, "出现意外的错误", msg.as_str()),
    };

    let mut main_lines = vec![
        Line::from(""), // spacing
        Line::from(vec![Span::styled(format!(" 状态: {} {} ", icon, status), Style::default().fg(color).add_modifier(Modifier::BOLD).add_modifier(Modifier::REVERSED))]),
        Line::from(""), Line::from(""),
    ];

    for line in details.lines() { main_lines.push(Line::from(Span::styled(line.to_string(), Style::default().fg(Color::White)))); }
    let main_block = Paragraph::new(main_lines)
        .alignment(Alignment::Center)
        .block(Block::default().title(" 操作面板 ").borders(Borders::ALL).border_type(BorderType::Rounded));
    f.render_widget(main_block, chunks[1]);

    let footer_text = Span::styled("Powered by Rust, Crossterm, Ratatui & Axum 🦀", Style::default().fg(Color::DarkGray));
    let footer = Paragraph::new(footer_text).alignment(Alignment::Center).block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded));
    f.render_widget(footer, chunks[2]);
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new();

    loop {
        terminal.draw(|f| ui(f, &app))?;

        // Check crossterm event non-blockingly so we don't stall Async tasks totally
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                match app.phase {
                    AppPhase::Init => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Char('s') => {
                            tokio::spawn(async { run_axum_server().await; });
                            app.phase = AppPhase::ServerRunning;
                        }
                        KeyCode::Char('b') => {
                            app.phase = AppPhase::Building;
                            terminal.draw(|f| ui(f, &app))?;
                            match build_static_site() {
                                Ok(_) => app.phase = AppPhase::BuildComplete,
                                Err(e) => app.phase = AppPhase::Error(e),
                            }
                        }
                        _ => {}
                    },
                    AppPhase::ServerRunning => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Char('b') => {
                            app.phase = AppPhase::Building;
                            terminal.draw(|f| ui(f, &app))?;
                            match build_static_site() {
                                Ok(_) => app.phase = AppPhase::BuildComplete,
                                Err(e) => app.phase = AppPhase::Error(e),
                            }
                        }
                        _ => {}
                    },
                    AppPhase::BuildComplete => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Char('d') => {
                            app.phase = AppPhase::Deploying;
                            terminal.draw(|f| ui(f, &app))?;
                            match deploy_to_git() {
                                Ok(_) => app.phase = AppPhase::Done,
                                Err(e) => app.phase = AppPhase::Error(e),
                            }
                        }
                        _ => {}
                    },
                    AppPhase::Done | AppPhase::Error(_) => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => break,
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;

    Ok(())
}
