// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::error::BrowserError;
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkNode {
    pub id: i64,
    pub profile_id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    pub url: Option<String>,
    pub is_folder: bool,
    pub position: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct BookmarkService {
    storage: StorageWorker,
}

fn validate_bookmark_url(raw: &str) -> Result<String, BrowserError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 4096
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_ascii_whitespace())
    {
        return Err(BrowserError::InvalidUrl(
            "Bookmark URL must be non-empty, <= 4096 bytes, and free of whitespace".to_string(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("banyux://"))
    {
        return Err(BrowserError::InvalidUrl(format!(
            "Unsupported bookmark URL scheme in '{trimmed}'"
        )));
    }
    Ok(trimmed.to_string())
}

fn verify_parent_folder(
    conn: &Connection,
    profile_id: i64,
    parent_id: Option<i64>,
) -> Result<(), BrowserError> {
    let Some(pid) = parent_id else {
        return Ok(());
    };
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT profile_id, is_folder FROM bookmarks WHERE id = ?1",
            params![pid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| BrowserError::Storage(format!("Failed checking parent folder: {e}")))?;

    match row {
        Some((owner, is_folder)) if owner == profile_id && is_folder == 1 => Ok(()),
        Some(_) => Err(BrowserError::Storage(
            "Parent bookmark node is not a folder in the same profile".to_string(),
        )),
        None => Err(BrowserError::Storage(format!(
            "Parent bookmark folder {pid} not found"
        ))),
    }
}

fn next_sibling_position(
    conn: &Connection,
    profile_id: i64,
    parent_id: Option<i64>,
) -> Result<i64, BrowserError> {
    let max_pos: Option<i64> = match parent_id {
        Some(pid) => conn
            .query_row(
                "SELECT MAX(position) FROM bookmarks WHERE profile_id = ?1 AND parent_id = ?2",
                params![profile_id, pid],
                |r| r.get(0),
            )
            .map_err(|e| BrowserError::Storage(format!("Failed reading position: {e}")))?,
        None => conn
            .query_row(
                "SELECT MAX(position) FROM bookmarks WHERE profile_id = ?1 AND parent_id IS NULL",
                params![profile_id],
                |r| r.get(0),
            )
            .map_err(|e| BrowserError::Storage(format!("Failed reading root position: {e}")))?,
    };
    Ok(max_pos.map(|p| p.saturating_add(1)).unwrap_or(0))
}

fn map_bookmark_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BookmarkNode> {
    let is_folder_int: i64 = row.get(5)?;
    Ok(BookmarkNode {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        parent_id: row.get(2)?,
        title: row.get(3)?,
        url: row.get(4)?,
        is_folder: is_folder_int != 0,
        position: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_html(raw: &str) -> String {
    raw.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

impl BookmarkService {
    pub fn new(storage: StorageWorker) -> Self {
        Self { storage }
    }

    pub fn create_folder(
        &self,
        profile_id: i64,
        parent_id: Option<i64>,
        title: &str,
    ) -> Result<BookmarkNode, BrowserError> {
        let clean_title = title.trim();
        if clean_title.is_empty() || clean_title.len() > 256 {
            return Err(BrowserError::Storage(
                "Folder title must be 1..=256 bytes".to_string(),
            ));
        }
        let title_owned = clean_title.to_string();

        self.storage.call(move |db| {
            verify_parent_folder(db.conn(), profile_id, parent_id)?;
            let pos = next_sibling_position(db.conn(), profile_id, parent_id)?;
            let now = unix_timestamp_secs();
            db.conn()
                .execute(
                    "INSERT INTO bookmarks
                     (profile_id, parent_id, title, url, is_folder, position, created_at, updated_at)
                     VALUES (?1, ?2, ?3, NULL, 1, ?4, ?5, ?5)",
                    params![profile_id, parent_id, title_owned, pos, now],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed creating folder: {e}")))?;
            let id = db.conn().last_insert_rowid();
            Ok(BookmarkNode {
                id,
                profile_id,
                parent_id,
                title: title_owned,
                url: None,
                is_folder: true,
                position: pos,
                created_at: now,
                updated_at: now,
            })
        })
    }

    pub fn add_bookmark(
        &self,
        profile_id: i64,
        parent_id: Option<i64>,
        title: &str,
        url: &str,
    ) -> Result<BookmarkNode, BrowserError> {
        let validated_url = validate_bookmark_url(url)?;
        let clean_title = if title.trim().is_empty() {
            validated_url.clone()
        } else {
            title.trim().chars().take(256).collect()
        };

        self.storage.call(move |db| {
            verify_parent_folder(db.conn(), profile_id, parent_id)?;
            let pos = next_sibling_position(db.conn(), profile_id, parent_id)?;
            let now = unix_timestamp_secs();
            db.conn()
                .execute(
                    "INSERT INTO bookmarks
                     (profile_id, parent_id, title, url, is_folder, position, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?6)",
                    params![profile_id, parent_id, clean_title, validated_url, pos, now],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed inserting bookmark: {e}")))?;
            let id = db.conn().last_insert_rowid();
            Ok(BookmarkNode {
                id,
                profile_id,
                parent_id,
                title: clean_title,
                url: Some(validated_url),
                is_folder: false,
                position: pos,
                created_at: now,
                updated_at: now,
            })
        })
    }

    pub fn update_bookmark(
        &self,
        profile_id: i64,
        id: i64,
        title: &str,
        url: Option<&str>,
    ) -> Result<BookmarkNode, BrowserError> {
        let clean_title = title.trim();
        if clean_title.is_empty() || clean_title.len() > 256 {
            return Err(BrowserError::Storage(
                "Bookmark title must be 1..=256 bytes".to_string(),
            ));
        }
        let validated_url = match url {
            Some(u) => Some(validate_bookmark_url(u)?),
            None => None,
        };
        let title_owned = clean_title.to_string();

        self.storage.call(move |db| {
            let existing: Option<BookmarkNode> = db
                .conn()
                .query_row(
                    "SELECT id, profile_id, parent_id, title, url, is_folder, position, created_at, updated_at
                     FROM bookmarks WHERE id = ?1 AND profile_id = ?2",
                    params![id, profile_id],
                    map_bookmark_row,
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed fetching bookmark: {e}")))?;

            let Some(node) = existing else {
                return Err(BrowserError::Storage(format!(
                    "Bookmark node {id} not found in profile {profile_id}"
                )));
            };

            let final_url = if node.is_folder {
                None
            } else {
                validated_url.or(node.url)
            };
            let now = unix_timestamp_secs();
            db.conn()
                .execute(
                    "UPDATE bookmarks SET title = ?1, url = ?2, updated_at = ?3
                     WHERE id = ?4 AND profile_id = ?5",
                    params![title_owned, final_url, now, id, profile_id],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed updating bookmark: {e}")))?;

            Ok(BookmarkNode {
                title: title_owned,
                url: final_url,
                updated_at: now,
                ..node
            })
        })
    }

    pub fn move_node(
        &self,
        profile_id: i64,
        id: i64,
        new_parent_id: Option<i64>,
        new_position: i64,
    ) -> Result<(), BrowserError> {
        if new_parent_id == Some(id) {
            return Err(BrowserError::Storage(
                "Cannot move a bookmark folder inside itself".to_string(),
            ));
        }

        self.storage.call(move |db| {
            let tx = db
                .conn_mut()
                .transaction()
                .map_err(|e| BrowserError::Storage(format!("Failed opening bookmark tx: {e}")))?;

            let exists: Option<i64> = tx
                .query_row(
                    "SELECT id FROM bookmarks WHERE id = ?1 AND profile_id = ?2",
                    params![id, profile_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed checking node: {e}")))?;
            if exists.is_none() {
                return Err(BrowserError::Storage(format!(
                    "Bookmark node {id} not found in profile {profile_id}"
                )));
            }

            verify_parent_folder(&tx, profile_id, new_parent_id)?;

            // Walk ancestor chain of `new_parent_id` to forbid cycles
            let mut cursor = new_parent_id;
            let mut hops = 0usize;
            while let Some(cur_id) = cursor {
                if cur_id == id {
                    return Err(BrowserError::Storage(
                        "Bookmark folder move rejected: cycle detected".to_string(),
                    ));
                }
                hops += 1;
                if hops > 256 {
                    return Err(BrowserError::Storage(
                        "Bookmark folder hierarchy exceeded maximum depth".to_string(),
                    ));
                }
                cursor = tx
                    .query_row(
                        "SELECT parent_id FROM bookmarks WHERE id = ?1 AND profile_id = ?2",
                        params![cur_id, profile_id],
                        |r| r.get::<_, Option<i64>>(0),
                    )
                    .optional()
                    .map_err(|e| {
                        BrowserError::Storage(format!("Failed walking bookmark ancestors: {e}"))
                    })?
                    .flatten();
            }

            tx.execute(
                "UPDATE bookmarks SET parent_id = ?1, position = ?2, updated_at = ?3
                 WHERE id = ?4 AND profile_id = ?5",
                params![
                    new_parent_id,
                    new_position.max(0),
                    unix_timestamp_secs(),
                    id,
                    profile_id
                ],
            )
            .map_err(|e| BrowserError::Storage(format!("Failed moving bookmark node: {e}")))?;

            tx.commit()
                .map_err(|e| BrowserError::Storage(format!("Failed committing move: {e}")))?;
            Ok(())
        })
    }

    pub fn remove_node(&self, profile_id: i64, id: i64) -> Result<bool, BrowserError> {
        self.storage.call(move |db| {
            let deleted = db
                .conn()
                .execute(
                    "DELETE FROM bookmarks WHERE id = ?1 AND profile_id = ?2",
                    params![id, profile_id],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed deleting bookmark: {e}")))?;
            Ok(deleted > 0)
        })
    }

    pub fn list_all(&self, profile_id: i64) -> Result<Vec<BookmarkNode>, BrowserError> {
        self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, parent_id, title, url, is_folder, position, created_at, updated_at
                     FROM bookmarks
                     WHERE profile_id = ?1
                     ORDER BY COALESCE(parent_id, 0) ASC, position ASC, id ASC",
                )
                .map_err(|e| BrowserError::Storage(format!("Failed preparing bookmark list: {e}")))?;
            let rows = stmt
                .query_map(params![profile_id], map_bookmark_row)
                .map_err(|e| BrowserError::Storage(format!("Failed querying bookmarks: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| BrowserError::Storage(format!("Invalid bookmark row: {e}")))?,
                );
            }
            Ok(out)
        })
    }

    pub fn search(&self, profile_id: i64, query: &str) -> Result<Vec<BookmarkNode>, BrowserError> {
        let pattern = format!("%{}%", query.trim().to_ascii_lowercase());
        self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, parent_id, title, url, is_folder, position, created_at, updated_at
                     FROM bookmarks
                     WHERE profile_id = ?1
                       AND (LOWER(title) LIKE ?2 OR LOWER(COALESCE(url, '')) LIKE ?2)
                     ORDER BY position ASC, id ASC",
                )
                .map_err(|e| BrowserError::Storage(format!("Failed preparing bookmark search: {e}")))?;
            let rows = stmt
                .query_map(params![profile_id, pattern], map_bookmark_row)
                .map_err(|e| BrowserError::Storage(format!("Failed searching bookmarks: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| BrowserError::Storage(format!("Invalid bookmark row: {e}")))?,
                );
            }
            Ok(out)
        })
    }

    pub fn export_json(&self, profile_id: i64) -> Result<String, BrowserError> {
        let all = self.list_all(profile_id)?;
        serde_json::to_string_pretty(&all)
            .map_err(|e| BrowserError::Storage(format!("Failed exporting bookmarks JSON: {e}")))
    }

    pub fn import_json(&self, profile_id: i64, raw_json: &str) -> Result<usize, BrowserError> {
        let parsed: Vec<BookmarkNode> = serde_json::from_str(raw_json)
            .map_err(|e| BrowserError::Storage(format!("Invalid bookmark JSON: {e}")))?;
        let mut id_remap = std::collections::HashMap::<i64, i64>::new();
        let mut count = 0usize;

        for node in parsed {
            let mapped_parent = node.parent_id.and_then(|old| id_remap.get(&old).copied());
            if node.is_folder {
                let created = self.create_folder(profile_id, mapped_parent, &node.title)?;
                id_remap.insert(node.id, created.id);
                count += 1;
            } else if let Some(url) = node.url.as_deref() {
                if validate_bookmark_url(url).is_ok() {
                    let created = self.add_bookmark(profile_id, mapped_parent, &node.title, url)?;
                    id_remap.insert(node.id, created.id);
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    pub fn export_netscape_html(&self, profile_id: i64) -> Result<String, BrowserError> {
        let all = self.list_all(profile_id)?;
        let mut html = String::from(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
             <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
             <TITLE>Bookmarks</TITLE>\n\
             <H1>Bookmarks</H1>\n\
             <DL><p>\n",
        );
        render_netscape_children(&all, None, 1, &mut html);
        html.push_str("</DL><p>\n");
        Ok(html)
    }

    pub fn import_netscape_html(&self, profile_id: i64, html: &str) -> Result<usize, BrowserError> {
        let mut folder_stack: Vec<Option<i64>> = vec![None];
        let mut pending_folder: Option<i64> = None;
        let mut imported = 0usize;

        for raw_line in html.lines() {
            let line = raw_line.trim();
            let upper = line.to_ascii_uppercase();

            if upper.starts_with("<DL") {
                if let Some(fid) = pending_folder.take() {
                    folder_stack.push(Some(fid));
                }
                continue;
            }
            if upper.starts_with("</DL") {
                if folder_stack.len() > 1 {
                    folder_stack.pop();
                }
                continue;
            }

            let current_parent = folder_stack.last().copied().flatten();
            if let Some(h3_title) = extract_tag_inner_text(line, "H3") {
                let title = unescape_html(&h3_title);
                if !title.trim().is_empty() {
                    let folder = self.create_folder(profile_id, current_parent, &title)?;
                    pending_folder = Some(folder.id);
                    imported += 1;
                }
            } else if let Some((href, a_title)) = extract_anchor_href_and_text(line) {
                let url = unescape_html(&href);
                let title = unescape_html(&a_title);
                if validate_bookmark_url(&url).is_ok() {
                    self.add_bookmark(profile_id, current_parent, &title, &url)?;
                    imported += 1;
                }
            }
        }

        Ok(imported)
    }
}

fn render_netscape_children(
    all: &[BookmarkNode],
    parent_id: Option<i64>,
    depth: usize,
    out: &mut String,
) {
    let indent = "    ".repeat(depth);
    for node in all.iter().filter(|n| n.parent_id == parent_id) {
        if node.is_folder {
            out.push_str(&format!(
                "{indent}<DT><H3>{}</H3>\n{indent}<DL><p>\n",
                escape_html(&node.title)
            ));
            render_netscape_children(all, Some(node.id), depth + 1, out);
            out.push_str(&format!("{indent}</DL><p>\n"));
        } else if let Some(url) = &node.url {
            out.push_str(&format!(
                "{indent}<DT><A HREF=\"{}\">{}</A>\n",
                escape_html(url),
                escape_html(&node.title)
            ));
        }
    }
}

fn extract_tag_inner_text(line: &str, tag_upper: &str) -> Option<String> {
    let upper = line.to_ascii_uppercase();
    let open_pat = format!("<{tag_upper}");
    let close_pat = format!("</{tag_upper}>");
    let start_tag = upper.find(&open_pat)?;
    let gt_rel = upper[start_tag..].find('>')?;
    let content_start = start_tag + gt_rel + 1;
    let end_rel = upper[content_start..].find(&close_pat)?;
    Some(line[content_start..content_start + end_rel].to_string())
}

fn extract_anchor_href_and_text(line: &str) -> Option<(String, String)> {
    let upper = line.to_ascii_uppercase();
    let a_start = upper.find("<A ")?;
    let gt_rel = upper[a_start..].find('>')?;
    let attrs = &line[a_start..a_start + gt_rel];
    let attrs_upper = &upper[a_start..a_start + gt_rel];

    let href_pos = attrs_upper.find("HREF=\"")?;
    let val_start = href_pos + "HREF=\"".len();
    let val_end_rel = attrs[val_start..].find('"')?;
    let href = attrs[val_start..val_start + val_end_rel].to_string();

    let content_start = a_start + gt_rel + 1;
    let close_rel = upper[content_start..].find("</A>")?;
    let text = line[content_start..content_start + close_rel].to_string();
    Some((href, text))
}
