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
    widgets::{Block, Borders, Paragraph},
    Terminal,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{self, Stdout},
    path::PathBuf,
    process::Command,
};
use walkdir::WalkDir;

const DEFAULT_REPO: &str = "git@github.com:chengmingchun/chengmingchun.github.io.git";
const OUTPUT_DIR: &str = "dist";

// ─── Shared Data Structures (copied from main.rs) ───────────────────────────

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

// ─── TUI App State ──────────────────────────────────────────────────────────

enum AppPhase {
    Init,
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
            status_msg: format!("准备就绪。默认部署目标: {}", DEFAULT_REPO),
        }
    }
}

// ─── Static Generator Logic ─────────────────────────────────────────────────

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

        posts.push(PostMeta {
            slug, title, date, tags, category, description, word_count: wc, read_minutes,
        });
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
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link href="https://fonts.googleapis.com/css2?family=Inter:wght@300;400;500;600;700&family=JetBrains+Mono:wght@400;500&display=swap" rel="stylesheet" />
  <link rel="stylesheet" href="/style.css" />
</head>
<body class="post-body">
  <div id="reading-progress"></div>

  <nav class="post-nav glass">
    <a href="/" class="back-btn">
      <span>←</span> 返回首页
    </a>
    <div class="post-nav-meta">
      <span class="category-badge" style="background: var(--cat-color)">{category}</span>
      <span class="read-time">☕ {read_min} 分钟阅读</span>
    </div>
  </nav>

  <div class="post-layout">
    <aside class="toc-sidebar" id="toc">
      <div class="toc-inner glass">
        <div class="toc-title">目录</div>
        <nav id="toc-nav"></nav>
      </div>
    </aside>

    <article class="post-article">
      <header class="post-header">
        <div class="post-tags">
          {tags_html}
        </div>
        <h1 class="post-title">{title}</h1>
        <p class="post-desc">{desc}</p>
        <div class="post-info">
          <time>{date}</time>
          <span>·</span>
          <span>{word_count} 字</span>
          <span>·</span>
          <span>{read_min} 分钟阅读</span>
        </div>
      </header>

      <div class="post-content markdown-body" id="post-content">
        {body}
      </div>

      <footer class="post-footer">
        <a href="/" class="btn-primary">← 返回文章列表</a>
      </footer>
    </article>
  </div>

  <script src="/post.js"></script>
</body>
</html>"#,
        title = meta.title,
        desc = meta.description,
        category = meta.category,
        read_min = meta.read_minutes,
        tags_html = meta.tags.iter().map(|t| format!(r#"<span class="tag">#{t}</span>"#)).collect::<Vec<_>>().join(""),
        date = meta.date,
        word_count = meta.word_count,
        body = body_html,
    )
}

fn build_static_site() -> Result<(), String> {
    let out_dir = PathBuf::from(OUTPUT_DIR);
    if out_dir.exists() {
        fs::remove_dir_all(&out_dir).map_err(|e| format!("无法清理 dist 目录: {}", e))?;
    }
    fs::create_dir_all(&out_dir).map_err(|e| format!("无法创建 dist 目录: {}", e))?;

    // Copy static files
    let static_dir = PathBuf::from("static");
    if static_dir.exists() {
        copy_dir_all(&static_dir, &out_dir).map_err(|e| format!("复制 static 资源失败: {}", e))?;
    }

    let posts_dir = PathBuf::from("posts");
    let mut posts = Vec::new();
    if posts_dir.exists() {
        posts = scan_posts(&posts_dir);

        // Generate JSON APIs API
        let api_dir = out_dir.join("api");
        fs::create_dir_all(&api_dir).unwrap();
        
        // /api/posts
        let posts_json = serde_json::json!({ "posts": posts }).to_string();
        fs::write(api_dir.join("posts"), posts_json).unwrap();
        
        // /api/categories
        let mut map: HashMap<String, usize> = HashMap::new();
        for p in &posts { *map.entry(p.category.clone()).or_insert(0) += 1; }
        let mut cats: Vec<CategoryInfo> = map.into_iter().map(|(name, count)| CategoryInfo { name, count }).collect();
        cats.sort_by(|a, b| b.count.cmp(&a.count));
        let cats_json = serde_json::json!({ "categories": cats }).to_string();
        fs::write(api_dir.join("categories"), cats_json).unwrap();

        // Build HTML pages for each post
        for post in &posts {
            let src_md = posts_dir.join(format!("{}.md", post.slug));
            if let Ok(content) = fs::read_to_string(&src_md) {
                let (_, body) = parse_frontmatter(&content);
                let html_body = render_markdown(body);
                let full_html = wrap_post_html(post, &html_body);
                
                // GitHub Pages needs an index.html inside the slug folder for clean URLs.
                // Notice the front end uses <a href="/post/${p.slug}"> so we need:
                // dist/post/<slug>/index.html
                let post_out_dir = out_dir.join("post").join(&post.slug);
                fs::create_dir_all(&post_out_dir).map_err(|e| format!("创建文章目录失败: {}", e))?;
                fs::write(post_out_dir.join("index.html"), full_html).map_err(|e| format!("写入文章失败: {}", e))?;
            }
        }
    }
    
    // Add .nojekyll to ensure GitHub Pages doesn't touch it
    fs::write(out_dir.join(".nojekyll"), "").unwrap();

    Ok(())
}

fn deploy_to_git() -> Result<(), String> {
    let out_dir = PathBuf::from(OUTPUT_DIR);
    if !out_dir.exists() {
        return Err("找不到 dist 目录，请先生成静态站点。".to_string());
    }

    // Git initialization
    run_cmd("git", &["init"], &out_dir)?;
    run_cmd("git", &["checkout", "-b", "main"], &out_dir).unwrap_or(()); // ignore branch error if exists
    run_cmd("git", &["add", "-A"], &out_dir)?;
    run_cmd("git", &["commit", "-m", "Deploy via TUI"], &out_dir)?;
    
    // Push to GitHub
    run_cmd("git", &["push", "-f", DEFAULT_REPO, "main"], &out_dir)?;
    
    Ok(())
}

fn run_cmd(cmd: &str, args: &[&str], curr_dir: &PathBuf) -> Result<(), String> {
    let output = Command::new(cmd)
        .args(args)
        .current_dir(curr_dir)
        .output()
        .map_err(|e| format!("运行命令 '{}' 失败: {}", cmd, e))?;
        
    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!("命令 '{}' 执行出错: {}", cmd, err_msg));
    }
    Ok(())
}

// ─── TUI UI & Loop ──────────────────────────────────────────────────────────

fn main() -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new();

    let res = run_app(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        println!("运行时错误: {:?}", err)
    }

    Ok(())
}

fn run_app<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|f| ui(f, app))?;

        if let Event::Key(key) = event::read()? {
            match app.phase {
                AppPhase::Init => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Enter => {
                        app.phase = AppPhase::Building;
                        app.status_msg = "正在生成静态站点...".to_string();
                        terminal.draw(|f| ui(f, app))?; // update UI before blocking
                        
                        match build_static_site() {
                            Ok(_) => {
                                app.phase = AppPhase::BuildComplete;
                                app.status_msg = "构建成功！准备好部署了吗？".to_string();
                            }
                            Err(e) => {
                                app.phase = AppPhase::Error(e);
                            }
                        }
                    }
                    _ => {}
                },
                AppPhase::BuildComplete => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Enter => {
                        app.phase = AppPhase::Deploying;
                        app.status_msg = "正在推送到 GitHub...".to_string();
                        terminal.draw(|f| ui(f, app))?; // update UI before blocking

                        match deploy_to_git() {
                            Ok(_) => {
                                app.phase = AppPhase::Done;
                                app.status_msg = "部署完成！🎉".to_string();
                            }
                            Err(e) => {
                                app.phase = AppPhase::Error(e);
                            }
                        }
                    }
                    _ => {}
                },
                AppPhase::Done | AppPhase::Error(_) => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => return Ok(()),
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

fn ui(f: &mut ratatui::Frame, app: &App) {
    let size = f.area();
    use ratatui::text::{Line, Span};
    use ratatui::widgets::BorderType;

    // Split the terminal into 3 vertical chunks: header, main content, footer
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints(
            [
                Constraint::Length(3), // Header
                Constraint::Min(10),   // Main panel
                Constraint::Length(3), // Footer
            ]
            .as_ref(),
        )
        .split(size);

    // ─── Header ───
    let header_text = Line::from(vec![
        Span::styled("🚀 Spring's Blog ", Style::default().fg(Color::LightMagenta).add_modifier(Modifier::BOLD)),
        Span::styled(" Deploy TUI", Style::default().fg(Color::LightCyan)),
    ]);
    let header = Paragraph::new(header_text)
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded));
    f.render_widget(header, chunks[0]);

    // ─── Main Content ───
    let (icon, color, status, details) = match &app.phase {
        AppPhase::Init => ("📌", Color::LightCyan, "系统就绪", format!("目标: {}\n\n- 按 [Enter] 提取日志并生成静态网页\n- 按 [q] 退出程序", DEFAULT_REPO)),
        AppPhase::Building => ("⏳", Color::Yellow, "打包构建中...", "正在扫描 Markdown，并编译带有独立路由的静态 HTML...".to_string()),
        AppPhase::BuildComplete => ("✅", Color::LightGreen, "构建完成", "静态网页现存于 dist 目录 📦\n\n- 按 [Enter] 一键发布到 Git Page\n- 按 [q] 退出 (不发布)".to_string()),
        AppPhase::Deploying => ("🔥", Color::Yellow, "Git 部署中...", "正在执行 Git 提交流程，用力推送到 Github 中...".to_string()),
        AppPhase::Done => ("🎉", Color::LightGreen, "部署大成功！", "你的博客页面已同步更新。\n\n- 按 [Enter] 或 [q] 凯旋退出".to_string()),
        AppPhase::Error(msg) => ("❌", Color::LightRed, "出现意外的错误", msg.clone()),
    };

    let mut main_lines = vec![
        Line::from(""), // spacing
        Line::from(vec![
            Span::styled(format!(" 状态: {} {} ", icon, status), Style::default().fg(color).add_modifier(Modifier::BOLD).add_modifier(Modifier::REVERSED)),
        ]),
        Line::from(""),
        Line::from(""),
    ];

    // Split details by newline and add to main lines
    for line in details.lines() {
        main_lines.push(Line::from(Span::styled(line.to_string(), Style::default().fg(Color::White))));
    }

    let main_block = Paragraph::new(main_lines)
        .alignment(Alignment::Center)
        .block(Block::default().title(" 操作面板 ").borders(Borders::ALL).border_type(BorderType::Rounded));
    f.render_widget(main_block, chunks[1]);

    // ─── Footer ───
    let footer_text = Span::styled(
        "Powered by Rust, Crossterm & Ratatui 🦀",
        Style::default().fg(Color::DarkGray),
    );
    let footer = Paragraph::new(footer_text)
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded));
    f.render_widget(footer, chunks[2]);
}
