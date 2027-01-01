use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Local {
        path: String,
    },
    Remote {
        host: String,
        path: String,
        #[serde(default)]
        user: Option<String>,
        #[serde(default)]
        port: Option<u16>,
    },
}
impl Target {
    pub fn path(&self) -> &str {
        match self {
            Self::Local { path } | Self::Remote { path, .. } => path,
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Local { .. } => "Local".into(),
            Self::Remote { host, .. } => host.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentFormat {
    Pdf,
    Png,
    Jpeg,
    Webp,
    Svg,
    Mermaid,
    Markdown,
}

impl DocumentFormat {
    pub fn from_name(name: &str) -> Self {
        match name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .as_deref()
        {
            Some("png") => Self::Png,
            Some("jpg" | "jpeg") => Self::Jpeg,
            Some("webp") => Self::Webp,
            Some("svg") => Self::Svg,
            Some("mmd" | "mermaid") => Self::Mermaid,
            Some("md" | "markdown") => Self::Markdown,
            _ => Self::Pdf,
        }
    }
}

impl DocumentFormat {
    pub fn supports_name(name: &str) -> bool {
        name.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "pdf"
                    | "png"
                    | "jpg"
                    | "jpeg"
                    | "webp"
                    | "svg"
                    | "mmd"
                    | "mermaid"
                    | "md"
                    | "markdown"
            )
        })
    }

    pub fn is_image(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Webp | Self::Svg)
    }
}

fn default_markdown_zoom() -> f64 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarkdownView {
    pub source: bool,
    pub fraction: f64,
    #[serde(default)]
    pub wide: bool,
    #[serde(default = "default_markdown_zoom")]
    pub zoom: f64,
}
impl Default for MarkdownView {
    fn default() -> Self {
        Self {
            source: false,
            fraction: 0.0,
            wide: false,
            zoom: default_markdown_zoom(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageView {
    pub mode: ImageZoomMode,
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageZoomMode {
    FitWidth,
    FitImage,
    Fill,
    Actual,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub page: u32,
    pub fraction: f64,
    pub zoom: String,
    pub rotation: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<MarkdownView>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            page: 1,
            fraction: 0.,
            zoom: "page-width".into(),
            rotation: 0,
            image: None,
            markdown: None,
        }
    }
}
impl View {
    pub fn sanitize(mut self) -> Self {
        self.page = self.page.max(1);
        self.fraction = if self.fraction.is_finite() {
            self.fraction.clamp(0., 1.)
        } else {
            0.
        };
        self.rotation = (self.rotation / 90 % 4) * 90;
        if !["page-width", "page-fit"].contains(&self.zoom.as_str())
            && !self
                .zoom
                .parse::<f64>()
                .is_ok_and(|s| s.is_finite() && (0.25..=5.).contains(&s))
        {
            self.zoom = "page-width".into();
        }
        self.image = self.image.filter(|image| {
            (0.01..=64.).contains(&image.scale)
                && (0.0..=1.0).contains(&image.x)
                && (0.0..=1.0).contains(&image.y)
        });
        if let Some(markdown) = &mut self.markdown {
            markdown.fraction = if markdown.fraction.is_finite() {
                markdown.fraction.clamp(0.0, 1.0)
            } else {
                0.0
            };
            markdown.zoom = if markdown.zoom.is_finite() && markdown.zoom > 0.0 {
                markdown.zoom.clamp(0.5, 2.5)
            } else {
                default_markdown_zoom()
            };
        }
        self
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Recent {
    pub id: String,
    pub target: Target,
    pub name: String,
    pub opened: u64,
    pub view: View,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_root: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub poll_ms: u64,
    pub verify_ms: u64,
    pub max_mb: u64,
    pub theme: String,
    /// How PDF pages are colored, in every document: original, night or contrast.
    pub page_colors: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            poll_ms: 1000,
            verify_ms: 15000,
            max_mb: 250,
            theme: "dark".into(),
            page_colors: "original".into(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub schema_version: u32,
    pub settings: Settings,
    pub recents: Vec<Recent>,
}
impl Default for Store {
    fn default() -> Self {
        Self {
            schema_version: 1,
            settings: Settings::default(),
            recents: vec![],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentStatus {
    Opening,
    Connecting,
    Reading,
    Downloading,
    Ready,
    Watching,
    Waiting,
    Reconnecting,
    Disconnected,
    Unavailable,
    Invalid,
}

#[derive(Clone, Serialize)]
pub struct DocumentInfo {
    pub id: String,
    pub oryc_id: String,
    pub target: Target,
    pub name: String,
    pub format: DocumentFormat,
    pub status: DocumentStatus,
    pub detail: String,
    pub generation: u64,
    pub revision: u64,
    pub snapshot: Option<String>,
    pub confirmed: Option<String>,
    pub rendered_revision: Option<u64>,
    #[cfg(feature = "backend")]
    #[serde(skip)]
    pub(crate) rendered: Option<crate::control::Rendered>,
    pub annotation: Option<crate::control::Highlight>,
    pub navigation: Option<crate::control::Navigation>,
    pub comments: Vec<crate::comments::Comment>,
    pub view: View,
    pub asset_root: Option<String>,
}
#[derive(Clone, Serialize)]
pub struct Prompt {
    pub label: String,
    pub echo: bool,
}
#[derive(Clone, Serialize)]
pub struct Challenge {
    pub id: String,
    pub owner: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub prompts: Vec<Prompt>,
}

#[derive(Clone, Serialize)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub directory: bool,
    pub size: Option<u64>,
}
#[derive(Clone, Serialize)]
pub struct Browser {
    pub id: String,
    pub host: String,
    pub path: String,
}
#[derive(Clone, Serialize)]
pub struct State {
    pub document: Option<DocumentInfo>,
    pub challenges: Vec<Challenge>,
    pub recents: Vec<Recent>,
    pub settings: Settings,
    pub warning: Option<String>,
    /// Set by the desktop app where CSS filters are too slow for PDF pages, so
    /// the interface recolors each page as it draws it.
    pub recolor_pages: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_view_defaults_and_sanitizes_zoom() {
        let legacy: MarkdownView =
            serde_json::from_str(r#"{"source":false,"fraction":0.25,"wide":true}"#).unwrap();
        assert_eq!(legacy.zoom, 1.0);
        assert_eq!(MarkdownView::default().zoom, 1.0);

        let sanitized_low = View {
            markdown: Some(MarkdownView {
                source: false,
                fraction: 0.5,
                wide: false,
                zoom: 0.1,
            }),
            ..View::default()
        }
        .sanitize();
        assert_eq!(sanitized_low.markdown.unwrap().zoom, 0.5);

        let sanitized_high = View {
            markdown: Some(MarkdownView {
                source: false,
                fraction: 0.5,
                wide: false,
                zoom: 8.0,
            }),
            ..View::default()
        }
        .sanitize();
        assert_eq!(sanitized_high.markdown.unwrap().zoom, 2.5);

        let sanitized_nan = View {
            markdown: Some(MarkdownView {
                source: false,
                fraction: 0.5,
                wide: false,
                zoom: f64::NAN,
            }),
            ..View::default()
        }
        .sanitize();
        assert_eq!(sanitized_nan.markdown.unwrap().zoom, 1.0);
    }
}
