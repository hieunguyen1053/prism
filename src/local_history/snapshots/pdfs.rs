//! Removing a TeX file must not turn its last compiled PDF into a new source.
//! Remember only the filesystem identity of each PDF for as long as it exists.
use super::*;

fn stamp(meta: &fs::Metadata) -> String {
    asset_stamp(meta).unwrap_or_else(|| {
        format!(
            "{}:{:?}:{:?}",
            meta.len(),
            meta.created().ok(),
            meta.modified().ok()
        )
    })
}

#[derive(Default)]
pub(crate) struct Outputs(BTreeMap<String, String>);

impl Outputs {
    pub(crate) fn contains(&self, path: &str, meta: &fs::Metadata) -> bool {
        self.0.get(path).is_some_and(|id| *id == stamp(meta))
    }
}

impl Archive {
    /// GitHub review can use the same classification without creating history.
    pub(crate) fn known_outputs(&self) -> Result<Outputs> {
        let path = self.snapshot_path()?;
        if !path.is_file() {
            return Ok(Outputs::default());
        }
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if !db.table_exists(None, "pdf_roles")? {
            return Ok(Outputs::default());
        }
        let mut stmt = db.prepare("SELECT path, stamp FROM pdf_roles WHERE generated=1")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Outputs(rows.collect::<rusqlite::Result<_>>()?))
    }
}

pub(super) struct Scan<'a> {
    db: &'a Connection,
    previous: BTreeMap<String, (String, bool)>,
}

impl<'a> Scan<'a> {
    pub(super) fn new(db: &'a Connection) -> Result<Self> {
        let mut query = db.prepare("SELECT path, stamp, generated FROM pdf_roles")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        Ok(Self {
            db,
            previous: rows.collect::<rusqlite::Result<_>>()?,
        })
    }

    pub(super) fn ignore(&mut self, path: &str, meta: &fs::Metadata, input: bool) -> Result<bool> {
        let stamp = stamp(meta);
        if let Some((old, generated)) = self.previous.remove(path)
            && old == stamp
        {
            // Undoing a source restore can reveal an existing input again.
            return Ok(!input || generated);
        }
        self.db.execute(
            "INSERT OR REPLACE INTO pdf_roles VALUES(?1, ?2, ?3)",
            params![path, stamp, !input],
        )?;
        Ok(!input)
    }

    pub(super) fn finish(self) -> Result<()> {
        for path in self.previous.keys() {
            self.db
                .execute("DELETE FROM pdf_roles WHERE path=?1", [path])?;
        }
        Ok(())
    }
}
