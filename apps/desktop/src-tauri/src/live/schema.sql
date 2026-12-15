begin;
create table if not exists accounts (
  id text primary key, name text not null, login_hash text not null,
  version integer not null default 0, portal_vault text, portal_checked text, created_at text not null
);
create table if not exists preferences (
  id integer primary key check (id = 1), mode text not null,
  active_account text references accounts(id) on delete set null,
  default_account text references accounts(id) on delete set null
);
insert or ignore into preferences values (1, 'fixture', null, null);
create table if not exists settings (
  account_id text primary key references accounts(id) on delete cascade,
  db_project text, db_vault text, db_checked text, git_config text
);
create table if not exists destinations (
  account_id text primary key references accounts(id) on delete cascade,
  data text not null
);
create table if not exists jobs (
  account_id text not null references accounts(id) on delete cascade,
  id text not null, kind text not null, operation_key text not null, target text not null,
  data text not null, primary key (account_id, id), unique (account_id, kind, operation_key)
);
create table if not exists saved_files (
  account_id text not null, job_id text not null, id text not null,
  folder_ref text not null, fingerprint text not null, data text not null,
  primary key (account_id, id),
  foreign key (account_id, job_id) references jobs(account_id, id) on delete cascade
);
create index if not exists saved_lookup on saved_files(account_id, folder_ref, fingerprint);
create table if not exists job_items (
  account_id text not null, job_id text not null, item_id text not null, data text not null,
  primary key (account_id, job_id, item_id),
  foreign key (account_id, job_id) references jobs(account_id, id) on delete cascade
);
create table if not exists vault_cleanup (
  service text not null, reference text not null, primary key (service, reference)
);
pragma user_version = 1;
commit;
