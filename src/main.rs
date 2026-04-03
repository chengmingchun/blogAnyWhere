use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use pulldown_cmark::{html, Options, Parser};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use tower_http::{cors::CorsLayer, services::ServeDir};
use walkdir::WalkDir;

// ─── Data Structures ────────────────────────────────────────────────────────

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

// ─── Frontmatter Parsing ────────────────────────────────────────────────────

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
            let body_start = end + 6; // skip closing ---\n
            let body = if body_start < content.len() {
                &content[body_start..]
            } else {
                ""
            };
            return (meta, body);
        }
    }
    (meta, content)
}

fn parse_tags(raw: &str) -> Vec<String> {
    // handles: ["Rust", "DP"] or Rust, DP
    let cleaned = raw.trim_matches(|c| c == '[' || c == ']');
    cleaned
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn word_count(text: &str) -> usize {
    // Count Chinese characters + Western words
    let chinese = text.chars().filter(|c| *c >= '\u{4e00}' && *c <= '\u{9fff}').count();
    let words = text.split_whitespace().count();
    chinese + words
}

// ─── Post Scanning ──────────────────────────────────────────────────────────

fn scan_posts(posts_dir: &PathBuf) -> Vec<PostMeta> {
    let mut posts = Vec::new();

    for entry in WalkDir::new(posts_dir)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "md").unwrap_or(false))
    {
        let path = entry.path();
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };

        let (meta, body) = parse_frontmatter(&content);

        // Build slug from relative path
        let rel = path.strip_prefix(posts_dir).unwrap_or(path);
        let slug = rel
            .with_extension("")
            .to_string_lossy()
            .replace('\\', "/");

        let title = meta.get("title").cloned().unwrap_or_else(|| slug.clone());
        let date = meta.get("date").cloned().unwrap_or_else(|| "2026-01-01".to_string());
        let category = meta
            .get("category")
            .cloned()
            .unwrap_or_else(|| {
                rel.components()
                    .next()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .unwrap_or_else(|| "未分类".to_string())
            });
        let description = meta.get("description").cloned().unwrap_or_default();
        let tags = meta
            .get("tags")
            .map(|t| parse_tags(t))
            .unwrap_or_default();

        let wc = word_count(body);
        let read_minutes = ((wc as f32 / 300.0).ceil() as usize).max(1);

        posts.push(PostMeta {
            slug,
            title,
            date,
            tags,
            category,
            description,
            word_count: wc,
            read_minutes,
        });
    }

    posts.sort_by(|a, b| b.date.cmp(&a.date));
    posts
}

// ─── Markdown → Styled HTML ─────────────────────────────────────────────────

fn render_markdown(md: &str) -> String {
    let options = Options::all();
    let parser = Parser::new_ext(md, options);
    let mut html_output = String::new();
    html::push_html(&mut html_output, parser);
    html_output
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
        tags_html = meta
            .tags
            .iter()
            .map(|t| format!(r#"<span class="tag">#{t}</span>"#))
            .collect::<Vec<_>>()
            .join(""),
        date = meta.date,
        word_count = meta.word_count,
        body = body_html,
    )
}

// ─── Route Handlers ──────────────────────────────────────────────────────────

async fn api_posts(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let posts = scan_posts(&state.posts_dir);
    Json(serde_json::json!({ "posts": posts }))
}

async fn api_categories(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let posts = scan_posts(&state.posts_dir);
    let mut map: HashMap<String, usize> = HashMap::new();
    for p in &posts {
        *map.entry(p.category.clone()).or_insert(0) += 1;
    }
    let mut cats: Vec<CategoryInfo> = map
        .into_iter()
        .map(|(name, count)| CategoryInfo { name, count })
        .collect();
    cats.sort_by(|a, b| b.count.cmp(&a.count));
    Json(serde_json::json!({ "categories": cats }))
}

async fn api_post(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response {
    let slug_clean = slug.trim_start_matches('/').to_string();
    let file_path = state.posts_dir.join(format!("{}.md", slug_clean));

    let content = match std::fs::read_to_string(&file_path) {
        Ok(c) => c,
        Err(_) => {
            return (StatusCode::NOT_FOUND, "文章未找到").into_response();
        }
    };

    let (fm, body) = parse_frontmatter(&content);
    let tags_raw = fm.get("tags").cloned().unwrap_or_default();
    let wc = word_count(body);
    let meta = PostMeta {
        slug: slug_clean,
        title: fm.get("title").cloned().unwrap_or_default(),
        date: fm.get("date").cloned().unwrap_or_default(),
        tags: parse_tags(&tags_raw),
        category: fm.get("category").cloned().unwrap_or_default(),
        description: fm.get("description").cloned().unwrap_or_default(),
        word_count: wc,
        read_minutes: ((wc as f32 / 300.0).ceil() as usize).max(1),
    };

    let html_body = render_markdown(body);
    let full_html = wrap_post_html(&meta, &html_body);

    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], full_html).into_response()
}

// Same as api_post but mounted at /post/* for browser navigation
async fn serve_post(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response {
    api_post(State(state), Path(slug)).await
}

// ─── Main ─────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("blog=info,tower_http=info")
        .init();

    let posts_dir = PathBuf::from("posts");
    if !posts_dir.exists() {
        std::fs::create_dir_all(&posts_dir).expect("无法创建 posts 目录");
    }

    let state = Arc::new(AppState { posts_dir });

    let app = Router::new()
        .route("/api/posts", get(api_posts))
        .route("/api/posts/*slug", get(api_post))
        .route("/api/categories", get(api_categories))
        .route("/post/*slug", get(serve_post))
        .nest_service("/", ServeDir::new("static").fallback(ServeDir::new("static")))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("无法绑定端口 3000");

    tracing::info!("🚀 Blog 服务器运行在 http://localhost:3000");
    axum::serve(listener, app).await.expect("服务器错误");
}
