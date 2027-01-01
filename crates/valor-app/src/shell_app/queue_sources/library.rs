use super::MediaItem;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

pub(super) struct Title {
    pub name: String,
    pub series: bool,
    pub indices: Vec<usize>,
    search: String,
}

#[derive(Default)]
pub(super) struct Library {
    pub items: Arc<Vec<MediaItem>>,
    pub titles: Vec<Title>,
    pub open: Option<usize>,
    pub selected: HashSet<String>,
    query: String,
    pub results: Vec<usize>,
}

pub(super) fn episode(item: &MediaItem) -> String {
    match (item.season_number, item.episode_number) {
        (Some(s), Some(e)) => format!("S{s:02}E{e:02}"),
        (_, Some(e)) => format!("E{e:02}"),
        _ => String::new(),
    }
}

impl Library {
    pub fn refresh(&mut self, items: &Arc<Vec<MediaItem>>) {
        if Arc::ptr_eq(items, &self.items) {
            return;
        }
        let previous = self.open.take().map(|i| self.titles[i].name.clone());
        self.items = items.clone();
        self.titles.clear();
        let mut series = HashMap::new();
        let mut available = HashSet::new();
        for (i, item) in items.iter().enumerate() {
            if item.is_missing
                || item.file_path.trim().is_empty()
                || !available.insert(&item.file_path)
            {
                continue;
            }
            let group = item
                .series_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let name = group.unwrap_or(&item.title);
            let index = match group {
                Some(key) => *series.entry(key).or_insert(self.titles.len()),
                None => self.titles.len(),
            };
            if index == self.titles.len() {
                self.titles.push(Title {
                    name: name.to_owned(),
                    series: group.is_some(),
                    indices: Vec::new(),
                    search: name.to_lowercase(),
                });
            }
            let title = &mut self.titles[index];
            title.indices.push(i);
            title
                .search
                .push_str(&format!("\n{} {}", episode(item), item.title).to_lowercase());
        }
        self.selected.retain(|path| available.contains(path));
        for (index, title) in self.titles.iter_mut().enumerate() {
            title
                .indices
                .sort_by_key(|&i| (items[i].season_number, items[i].episode_number));
            if title.series && previous.as_ref() == Some(&title.name) {
                self.open = Some(index);
            }
        }
        self.refilter();
    }

    pub fn filter(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        if self.query != query {
            self.query = query;
            self.refilter();
        }
    }

    fn refilter(&mut self) {
        self.results = self
            .titles
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.search.contains(&self.query).then_some(i))
            .collect();
    }

    pub fn toggle(&mut self, index: usize) {
        let path = &self.items[index].file_path;
        if !self.selected.remove(path) {
            self.selected.insert(path.clone());
        }
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.titles
            .iter()
            .flat_map(|t| &t.indices)
            .map(|&i| &self.items[i].file_path)
            .filter(|path| self.selected.contains(*path))
            .map(PathBuf::from)
            .collect()
    }
}
