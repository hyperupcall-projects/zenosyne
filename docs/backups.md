# Backups

The desktop app can save a copy of its database once a day. Turn it on in
**Settings → Desktop preferences → Backups → Back up the database daily**. The
Android app does not make backups: its data is on the sync server, and its
database is in storage that cannot be reached without root.

## What is saved

The whole database, `zenosyne.sqlite3`: habits, alarms, projects and life
areas, routines, brain dumps, work sessions, settings, what sync knows of them and
the caches of Google data. The copy includes changes that are still in the
database's write-ahead log, and it is consistent even while the app is writing.

It does **not** include:

- `secrets.json` (Google tokens, the encryption password and the sync server's password).
- The notes folder. Your notes are Markdown files and are not in the database.
- Anything stored only in Google (events, tasks and contacts live there; the
  database only holds a cache).

## When and where

The app checks about a minute after it starts and then every 10 minutes. If
there is no backup for today's date yet, it makes one. Backups are only made
while the app is running. If it was closed for a few days, it makes one the
next time it starts, but it does not fill in the missed days.

Backups go to `~/.local/share/zenosyne/backups/`, next to the database. The
info symbol beside "Backups" shows the folder too.

Each backup is a single gzip file named for its day, for example
`zenosyne-2026-12-11.sqlite3.gz`, which is about 1 MB for a 10 MB database.
After each new backup, older ones are deleted until what remains is the newest
backup from each of:

- the last 7 days that have a backup,
- the last 4 weeks that have one, and
- the last 12 months that have one.

That is at most about 20 files. Only files named like a backup are ever
deleted, so you can keep other files in the folder. To keep a backup for good,
copy it somewhere else or rename it (e.g. `keep-zenosyne-2026-12-11.sqlite3.gz`).
The backups are on the same disk as the database. To survive a failed disk,
copy the folder elsewhere too, for instance with your usual backup tool or
Syncthing.

## Checking a backup

```sh
gzip -t zenosyne-2026-12-11.sqlite3.gz && echo intact
```

Each backup was checked with SQLite's `PRAGMA integrity_check` before it was
saved. To look inside one without touching the app, unpack it somewhere else
and open it read-only:

```sh
gunzip -c ~/.local/share/zenosyne/backups/zenosyne-2026-12-11.sqlite3.gz > /tmp/old.sqlite3
sqlite3 -readonly /tmp/old.sqlite3 '.tables'
```

## Restoring

1. Quit everything that has the database open: the panel, the dock, the Dioxus
   app if it is running, and the background services.

   ```sh
   systemctl --user stop zenosyne.service zenosyne-shortcuts.service zenosyne-database-sync.service
   ```

   This should print nothing once everything has let go of the database:

   ```sh
   fuser ~/.local/share/zenosyne/zenosyne.sqlite3*
   ```

2. Move the current database aside rather than deleting it. Its `-wal` and
   `-shm` files belong to it and **must** move with it. If they are left
   behind, SQLite will apply them to the restored file and damage it.

   ```sh
   cd ~/.local/share/zenosyne
   aside="before-restore-$(date +%Y%m%d-%H%M%S)"
   mkdir "$aside"
   mv zenosyne.sqlite3 zenosyne.sqlite3-wal zenosyne.sqlite3-shm "$aside"/ 2>/dev/null
   ls zenosyne.sqlite3* 2>/dev/null   # should print nothing
   ```

3. Unpack the backup in its place and check it.

   ```sh
   gunzip -c backups/zenosyne-2026-12-11.sqlite3.gz > zenosyne.sqlite3
   chmod 600 zenosyne.sqlite3
   sqlite3 zenosyne.sqlite3 'PRAGMA integrity_check'   # should print: ok
   ```

4. Start Zenosyne and the services again.

   ```sh
   systemctl --user start zenosyne.service zenosyne-shortcuts.service zenosyne-database-sync.service
   ```

If anything is wrong, quit again and move the files from the `before-restore-…`
folder back.

## With database sync

Restoring brings back this device's database as it was when the backup was
taken, but database sync then brings it up to date with the server. Shared data
(habits, projects, routines, settings and the like) that changed after the
backup, on any device, comes back from the server, and that includes deletions.
So a restore is the right tool when the local file is damaged or lost. It will
not undo a change that has already synced. Sync notices that the file is an
older copy by itself; there is nothing to reset.

Do not run Zenosyne on two copies of one database at the same time, on one
computer or two. Both would send edits under the same name. Set up a second
device with an empty database and let it sync.

To get back something that was deleted or overwritten and then synced, unpack
the backup to a separate file (see [Checking a backup](#checking-a-backup)),
find what you need in it, and enter it again in the app.

On a device where no sync server has been entered yet, the restored database
stays as it was in the backup.

## Before the move to field-by-field sync

The first version with [schema 24](./database-schema.md#moving-from-the-old-formats)
saves one copy of the database as it was, next to it, as
`zenosyne-before-sync-v2.sqlite3`. This happens on the phone too, and whether or
not daily backups are on. It is never deleted automatically: remove it once you
are happy that everything arrived.
