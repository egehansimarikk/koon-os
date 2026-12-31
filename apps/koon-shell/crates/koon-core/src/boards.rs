//! Picture boards for drawings and wallpapers, as in the left sidebar.
//! Blocking. Only what a board rates as safe is asked for, and what it sends
//! with another rating all the same is left out.

use std::path::PathBuf;

use serde_json::Value;

use crate::impulse::Options;
use crate::services::{bytes_from, encode, json_from};

pub struct Board {
    pub id: &'static str,
    pub name: &'static str,
    api: &'static str,
    /// Where tags are looked up, before what is typed and after it.
    tags: Option<(&'static str, &'static str)>,
    pub about: (&'static str, &'static str),
}

pub const BOARDS: [Board; 7] = [
    Board {
        id: "konachan",
        name: "Konachan",
        api: "https://konachan.net/post.json",
        tags: Some((
            "https://konachan.net/tag.json?order=count&limit=10&name=",
            "*",
        )),
        about: ("Desktop wallpapers", "Masaüstü duvar kâğıtları"),
    },
    Board {
        id: "yandere",
        name: "yande.re",
        api: "https://yande.re/post.json",
        tags: Some(("https://yande.re/tag.json?order=count&limit=10&name=", "*")),
        about: ("All-rounder, good quality", "Her türden, iyi kalite"),
    },
    Board {
        id: "zerochan",
        name: "Zerochan",
        api: "https://www.zerochan.net/?json",
        tags: None,
        about: (
            "Excellent quality; type a colour",
            "Çok iyi kalite; bir renk yaz",
        ),
    },
    Board {
        id: "danbooru",
        name: "Danbooru",
        api: "https://danbooru.donmai.us/posts.json",
        tags: Some((
            "https://danbooru.donmai.us/tags.json?limit=10&search[order]=count&search[name_matches]=",
            "*",
        )),
        about: (
            "The most pictures, mixed quality",
            "En çok resim, karışık kalite",
        ),
    },
    Board {
        id: "gelbooru",
        name: "Gelbooru",
        api: "https://gelbooru.com/index.php?page=dapi&s=post&q=index&json=1",
        tags: Some((
            "https://gelbooru.com/index.php?page=dapi&s=tag&q=index&json=1&orderby=count&limit=10&name_pattern=",
            "%",
        )),
        about: ("Many pictures, mixed quality", "Çok resim, karışık kalite"),
    },
    Board {
        id: "waifu.im",
        name: "waifu.im",
        api: "https://api.waifu.im/images",
        tags: Some(("https://api.waifu.im/tags?Name=", "")),
        about: (
            "Characters, excellent quality",
            "Karakterler, çok iyi kalite",
        ),
    },
    Board {
        id: "t.alcy.cc",
        name: "Alcy",
        api: "https://t.alcy.cc/",
        tags: None,
        about: (
            "Large pictures; try fj for landscapes",
            "Büyük resimler; manzara için fj",
        ),
    },
];

pub fn board(id: &str) -> Option<&'static Board> {
    BOARDS.iter().find(|board| board.id == id)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub width: f32,
    pub height: f32,
    pub tags: String,
    preview: String,
    pub file: String,
    pub source: String,
}

impl Post {
    /// For tests and previews.
    pub fn sample(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            tags: "sky clouds".into(),
            preview: String::new(),
            file: String::new(),
            source: String::new(),
        }
    }
}

fn query(board: &Board, tags: &[String], limit: u32, page: u32) -> String {
    let words = tags.join(" ");
    let api = board.api;
    match board.id {
        "zerochan" => format!("{api}&c={}&l={limit}&s=fav&t=1&p={page}", encode(&words)),
        "waifu.im" => {
            let tags = tags
                .iter()
                .map(|tag| format!("&IncludedTags={}", encode(&tag.to_lowercase())));
            let tags: String = tags.collect();
            format!(
                "{api}?PageSize={}&Page={page}&IsNsfw=False{tags}",
                limit.min(30)
            )
        }
        "t.alcy.cc" => format!("{api}{}?json&quantity={limit}", encode(&words)),
        "gelbooru" => {
            let words = encode(&format!("{words} rating:general"));
            format!(
                "{api}&tags={words}&limit={limit}&pid={}",
                page.saturating_sub(1)
            )
        }
        _ => {
            // Danbooru calls it general.
            let rating = if board.id == "danbooru" {
                "rating:g"
            } else {
                "rating:safe"
            };
            let words = encode(format!("{words} {rating}").trim());
            format!("{api}?tags={words}&limit={limit}&page={page}")
        }
    }
}

/// The page of the artist rather than the file there, which Pixiv refuses.
fn source_page(source: &str) -> String {
    let name = source.rsplit('/').next().unwrap_or_default();
    match name.split_once("_p") {
        Some((id, _)) if source.contains("pximg.net") => {
            format!("https://www.pixiv.net/artworks/{id}")
        }
        _ => source.to_owned(),
    }
}

fn posts(board: &Board, answer: &Value) -> Vec<Post> {
    if let Some(lines) = answer.as_str() {
        let lines = lines.lines().map(str::trim);
        let lines = lines.filter(|line| line.starts_with("https://"));
        return lines
            .map(|line| Post {
                width: 1.,
                height: 1.,
                tags: String::new(),
                preview: line.into(),
                file: line.into(),
                source: line.into(),
            })
            .collect();
    }
    let list = match board.id {
        "gelbooru" => &answer["post"],
        "zerochan" | "waifu.im" => &answer["items"],
        _ => answer,
    };
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|post| {
        let text = |keys: &[&str]| {
            let found = keys.iter().filter_map(|key| post[*key].as_str());
            found.map(str::to_owned).find(|text| !text.is_empty())
        };
        let safe = match board.id {
            "zerochan" => true,
            "waifu.im" => post["isNsfw"].as_bool() == Some(false),
            "danbooru" => post["rating"] == "g",
            "gelbooru" => post["rating"] == "general",
            _ => post["rating"] == "s",
        };
        if !safe {
            return None;
        }
        let number = |keys: [&str; 2]| keys.iter().find_map(|key| post[*key].as_f64());
        let tags = match &post["tags"] {
            Value::Array(tags) => {
                let tags = tags
                    .iter()
                    .filter_map(|t| t.as_str().or(t["name"].as_str()));
                tags.collect::<Vec<_>>().join(" ")
            }
            _ => text(&["tags", "tag_string"]).unwrap_or_default(),
        };
        let preview = text(&["preview_url", "preview_file_url", "thumbnail", "url"])?;
        let file = text(&[
            "file_url",
            "large_file_url",
            "sample_url",
            "url",
            "thumbnail",
        ])?;
        Some(Post {
            width: number(["width", "image_width"])?.max(1.) as f32,
            height: number(["height", "image_height"])?.max(1.) as f32,
            tags,
            preview,
            source: source_page(&text(&["source"]).unwrap_or_else(|| file.clone())),
            file,
        })
    })
    .collect()
}

pub fn search(o: &Options, board: &Board, tags: &[String], page: u32) -> Result<Vec<Post>, String> {
    let limit = o.number("sidebar.booru.limit").clamp(1., 100.) as u32;
    Ok(posts(
        board,
        &json_from(o, &query(board, tags, limit, page))?,
    ))
}

/// Tags that begin like this.
pub fn suggest(o: &Options, board: &Board, start: &str) -> Vec<String> {
    let Some((before, after)) = board.tags else {
        return Vec::new();
    };
    let url = format!("{before}{}{after}", encode(start));
    let Ok(answer) = json_from(o, &url) else {
        return Vec::new();
    };
    let list = match board.id {
        "gelbooru" => &answer["tag"],
        "waifu.im" => &answer["items"],
        _ => &answer,
    };
    let list = list.as_array().into_iter().flatten();
    let names = list.filter_map(|tag| tag["name"].as_str().map(str::to_owned));
    names.take(10).collect()
}

pub fn preview(o: &Options, post: &Post) -> Result<image::DynamicImage, String> {
    let bytes = bytes_from(o, &post.preview)?;
    image::load_from_memory(&bytes).map_err(|err| err.to_string())
}

/// Saves the picture in `~/Pictures/Koon` and tells where.
pub fn download(o: &Options, post: &Post) -> Result<PathBuf, String> {
    let bytes = bytes_from(o, &post.file)?;
    let format = image::guess_format(&bytes).map_err(|err| err.to_string())?;
    let kind = format.extensions_str().first().copied().unwrap_or("jpg");
    let home = std::env::var_os("HOME").ok_or("no home folder")?;
    let folder = PathBuf::from(home).join("Pictures/Koon");
    std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    let name = post.file.split('?').next().unwrap_or_default();
    let name = name.rsplit('/').next().unwrap_or_default();
    let name: String = name
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
        .take(80)
        .collect();
    let name = if name.is_empty() {
        "picture".into()
    } else {
        name
    };
    let path = folder.join(format!("{name}.{kind}"));
    std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
    Ok(path)
}

/// Rows of pictures that fill `width`, each no lower than `lowest`: x, y, width
/// and height of each picture, and the height of them all.
pub fn rows(posts: &[Post], width: f32, gap: f32, lowest: f32) -> (Vec<[f32; 4]>, f32) {
    let mut places = Vec::with_capacity(posts.len());
    let mut y = 0.;
    let mut start = 0;
    while start < posts.len() {
        let mut ratios = 0.;
        let mut end = start;
        let mut height = 0.;
        while end < posts.len() {
            let ratio = (posts[end].width / posts[end].height).clamp(0.4, 3.);
            let room = width - gap * (end - start) as f32;
            let lower = room / (ratios + ratio);
            if end > start && lower < lowest {
                break;
            }
            ratios += ratio;
            height = lower;
            end += 1;
        }
        // The last few are not blown up.
        let height = height.min(lowest * 2.);
        let mut x = 0.;
        for post in &posts[start..end] {
            let wide = (post.width / post.height).clamp(0.4, 3.) * height;
            places.push([x, y, wide, height]);
            x += wide + gap;
        }
        y += height + gap;
        start = end;
    }
    (places, (y - gap).max(0.))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_safe_pictures_are_asked_for_and_shown() {
        for board in &BOARDS {
            let url = query(board, &["sky".into()], 20, 1);
            let free = ["zerochan", "t.alcy.cc"].contains(&board.id);
            assert!(
                free || url.contains("rating%3A") || url.contains("IsNsfw=False"),
                "{url}"
            );
        }
        let post = |rating: &str| {
            json!({"rating": rating, "width": 200, "height": 100, "tags": "sky", "preview_url":
                "https://a.example/p.jpg", "file_url": "https://a.example/f.png", "source": ""})
        };
        let answer = json!([post("s"), post("q"), post("e")]);
        let found = posts(board("yandere").unwrap(), &answer);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source, "https://a.example/f.png");
        // One without a rating is not known to be safe.
        let unrated =
            json!([{"width": 1, "height": 1, "preview_url": "https://a", "file_url": "https://a"}]);
        assert!(posts(board("konachan").unwrap(), &unrated).is_empty());
    }

    #[test]
    fn the_artists_page_is_the_source() {
        let file = "https://i.pximg.net/img-original/img/2026/01/01/123456_p0.png";
        assert_eq!(source_page(file), "https://www.pixiv.net/artworks/123456");
    }

    #[test]
    fn rows_fill_the_width() {
        let post = |width: f32| Post {
            width,
            height: 1.,
            tags: String::new(),
            preview: String::new(),
            file: String::new(),
            source: String::new(),
        };
        let (places, height) = rows(&[post(1.), post(1.), post(1.), post(2.)], 400., 5., 120.);
        let [x, y, width, _] = places[2];
        assert_eq!(y, 0.);
        assert!((x + width - 400.).abs() < 0.1);
        assert!(places[3][1] > 0. && height <= 400.);
        assert_eq!(rows(&[], 400., 5., 120.), (Vec::new(), 0.));
    }
}
