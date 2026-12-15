begin;
create table public.ogk_bills_v1 (
  owner_id uuid not null references auth.users(id),
  account_id uuid not null,
  registration_proc_number text not null check (btrim(registration_proc_number) <> ''),
  dept_sn text not null check (btrim(dept_sn) <> ''),
  registration_number text not null,
  request_date date not null,
  request_subject text not null,
  request_description text not null,
  proc_org_name text,
  proc_org_full_name text,
  proc_org_dept_name text,
  open_status text,
  open_status_code text,
  notice_date date,
  result_description text,
  notice_state text not null check (notice_state in ('pending','notified','unknown')),
  primary key (owner_id, account_id, registration_proc_number, dept_sn)
);
create index ogk_bills_v1_pending on public.ogk_bills_v1
  (owner_id, account_id, notice_state, registration_proc_number, dept_sn);
alter table public.ogk_bills_v1 enable row level security;
revoke all on public.ogk_bills_v1 from public, anon, authenticated;
grant select, insert, update on public.ogk_bills_v1 to authenticated;
create policy ogk_read on public.ogk_bills_v1 for select to authenticated
  using ((select auth.uid()) = owner_id);
create policy ogk_add on public.ogk_bills_v1 for insert to authenticated
  with check ((select auth.uid()) = owner_id);
create policy ogk_change on public.ogk_bills_v1 for update to authenticated
  using ((select auth.uid()) = owner_id)
  with check ((select auth.uid()) = owner_id);
commit;
