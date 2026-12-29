//! Views across every project, asked for explicitly and never by a hook.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::briefing::{Entry, due, page};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::record::{Item, Status};
use crate::store::{self, Project};
use crate::text::{item_line, short_path, unreadable_text};
use crate::waiting::Waits;

/// Every item in the store, plus the projects that could not be read.
pub struct Survey {
    projects: Vec<(String, Vec<Item>)>,
    waits: Waits,
    unreadable: Vec<String>,
}

#[derive(Serialize)]
pub struct Projects {
    as_of: Date,
    projects: Vec<Row>,
    unreadable: Vec<String>,
}

#[derive(Serialize)]
struct Row {
    project: String,
    due: usize,
    open: usize,
    paths: Vec<PathBuf>,
}

#[derive(Serialize)]
pub struct Review {
    as_of: Date,
    items: Vec<Entry>,
    omitted: usize,
    waiting: usize,
    unreadable: Vec<String>,
}

impl Survey {
    /// Read all projects. One broken project is reported, not fatal.
    pub fn read(data_dir: &Path, config: &Config, warnings: &mut Vec<String>) -> Result<Self> {
        let mut slugs: BTreeSet<String> = store::list(data_dir)?.into_iter().collect();
        slugs.extend(config.bindings().map(|(slug, _)| slug.to_owned()));
        let mut survey = Self {
            projects: Vec::new(),
            waits: Waits::default(),
            unreadable: Vec::new(),
        };
        for slug in slugs {
            let items = Project::open(data_dir, &slug).and_then(|project| match project {
                Some(project) => {
                    warnings.extend(project.conflict_warnings()?);
                    let items = project.scan()?.complete(&slug)?;
                    survey.waits.read(&project, &items, warnings);
                    Ok(items)
                }
                None => Err(Error::storage(format!(
                    "the store has no complete project named {slug}"
                ))),
            });
            match items {
                Ok(items) => survey.projects.push((slug, items)),
                Err(e) => {
                    warnings.push(e.to_string());
                    survey.unreadable.push(slug);
                }
            }
        }
        Ok(survey)
    }

    pub fn projects(&self, config: &Config, today: Date, tz: &TimeZone) -> Projects {
        let row = |(slug, items): &(String, Vec<Item>)| Row {
            project: slug.clone(),
            due: self.due(slug, items, today, tz).len(),
            open: items
                .iter()
                .filter(|item| item.status == Status::Open)
                .count(),
            paths: config
                .bindings()
                .filter(|(bound, _)| bound == slug)
                .map(|(_, root)| root.into())
                .collect(),
        };
        Projects {
            as_of: today,
            projects: self.projects.iter().map(row).collect(),
            unreadable: self.unreadable.clone(),
        }
    }

    pub fn review(&self, today: Date, tz: &TimeZone) -> Review {
        let due = due(self.items(), &self.waits, today, tz);
        let (items, omitted) = page(&due, |project, item| {
            Entry::in_project(project, item, &self.waits)
        });
        Review {
            as_of: today,
            items,
            omitted,
            waiting: self
                .projects
                .iter()
                .map(|(_, items)| self.held(items))
                .sum(),
            unreadable: self.unreadable.clone(),
        }
    }

    /// Everything due, grouped by project, for a person at a terminal.
    pub fn review_text(&self, today: Date, tz: &TimeZone) -> String {
        let total = due(self.items(), &self.waits, today, tz).len();
        let mut out = match total {
            0 => format!("Nothing due on {today}\n"),
            _ => format!("{total} due on {today}\n"),
        };
        for (slug, items) in &self.projects {
            let due = self.due(slug, items, today, tz);
            if !due.is_empty() {
                out.push_str(&format!("\n{slug}\n"));
            }
            out.extend(
                due.iter()
                    .map(|(slug, item)| item_line(slug, item, &self.waits)),
            );
        }
        let waiting: Vec<_> = self
            .projects
            .iter()
            .map(|(slug, items)| (slug, self.held(items)))
            .filter(|(_, held)| *held > 0)
            .map(|(slug, held)| format!("{slug} {held}"))
            .collect();
        if !waiting.is_empty() {
            out += &format!("\nWaiting without a date: {}\n", waiting.join(", "));
        }
        out + &unreadable_text(&self.unreadable)
    }

    fn due<'a>(
        &self,
        slug: &'a str,
        items: &'a [Item],
        today: Date,
        tz: &TimeZone,
    ) -> Vec<(&'a str, &'a Item)> {
        due(
            items.iter().map(|item| (slug, item)),
            &self.waits,
            today,
            tz,
        )
    }

    fn held(&self, items: &[Item]) -> usize {
        items.iter().filter(|item| self.waits.holds(item)).count()
    }

    pub fn unreadable(&self) -> &[String] {
        &self.unreadable
    }

    pub fn items(&self) -> impl Iterator<Item = (&str, &Item)> {
        self.projects
            .iter()
            .flat_map(|(slug, items)| items.iter().map(move |item| (slug.as_str(), item)))
    }
}

impl Projects {
    pub fn text(&self, home: &Path) -> String {
        if self.projects.is_empty() && self.unreadable.is_empty() {
            return "No projects yet. Run ravel init SLUG in a project folder.\n".to_owned();
        }
        let width = self
            .projects
            .iter()
            .map(|row| row.project.len())
            .max()
            .unwrap_or(0)
            .max("PROJECT".len());
        let mut out = format!("{:<width$}  DUE  OPEN  FOLDERS\n", "PROJECT");
        for row in &self.projects {
            let paths: Vec<_> = row
                .paths
                .iter()
                .map(|path| short_path(path, home))
                .collect();
            let paths = match paths.is_empty() {
                true => "(no folder on this machine)".to_owned(),
                false => paths.join(", "),
            };
            out.push_str(&format!(
                "{:<width$}  {:>3}  {:>4}  {paths}\n",
                row.project, row.due, row.open
            ));
        }
        out + &unreadable_text(&self.unreadable)
    }
}
