-- A change to WhatsApp's tables, such as who may see a number, is part of the structure
-- too: it shows before it is approved, and undoing it has to put it back. The tables are
-- told by their columns, because a table of its own means the business has made something.
CREATE FUNCTION blank.org_schema_whatsapp() RETURNS TABLE (kind text, name text, definition text)
LANGUAGE sql STABLE
SET search_path = pg_catalog
AS $$
    SELECT 'column', 'whatsapp.' || c.relname || '.' || a.attname,
           format_type(a.atttypid, a.atttypmod)
           || CASE WHEN a.attnotnull THEN ' not null' ELSE '' END
      FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
     WHERE c.relnamespace = 'whatsapp'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm')
       AND a.attnum > 0 AND NOT a.attisdropped
  UNION ALL
    SELECT 'row security', 'whatsapp.' || c.relname,
           CASE WHEN c.relrowsecurity THEN 'on' ELSE 'off' END
           || CASE WHEN c.relforcerowsecurity THEN ', also for the owner' ELSE '' END
      FROM pg_class c
     WHERE c.relnamespace = 'whatsapp'::regnamespace AND c.relkind IN ('r', 'p')
  UNION ALL
    SELECT 'policy', 'whatsapp.' || p.tablename || '.' || p.policyname,
           lower(p.permissive) || ' for ' || lower(p.cmd) || ' to '
           || (SELECT string_agg(r::text, ', ' ORDER BY r::text) FROM unnest(p.roles) r)
           || coalesce(' using (' || p.qual || ')', '')
           || coalesce(' with check (' || p.with_check || ')', '')
      FROM pg_policies p
     WHERE p.schemaname = 'whatsapp'
  UNION ALL
    SELECT 'rights', 'whatsapp.' || c.relname, coalesce(blank.acl_text(c.relacl), 'none')
      FROM pg_class c
     WHERE c.relnamespace = 'whatsapp'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm')
  UNION ALL
    SELECT 'rights', 'whatsapp.' || c.relname || '.' || a.attname, blank.acl_text(a.attacl)
      FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
     WHERE c.relnamespace = 'whatsapp'::regnamespace AND a.attnum > 0 AND NOT a.attisdropped
       AND blank.acl_text(a.attacl) IS NOT NULL
  UNION ALL
    SELECT 'rights on the schema', n.nspname::text, coalesce(blank.acl_text(n.nspacl), 'none')
      FROM pg_namespace n WHERE n.nspname = 'whatsapp'
$$;

REVOKE ALL ON FUNCTION blank.org_schema_whatsapp() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.org_schema_whatsapp() TO org;

CREATE OR REPLACE FUNCTION blank.org_schema() RETURNS TABLE (kind text, name text, definition text)
LANGUAGE sql STABLE
SET search_path = pg_catalog
AS $$
    SELECT kind, name, definition FROM (
        SELECT * FROM blank.org_schema_base()
      UNION ALL
        SELECT * FROM blank.org_schema_kinds()
      UNION ALL
        SELECT * FROM blank.org_schema_rights()
      UNION ALL
        SELECT * FROM blank.org_schema_whatsapp()
    ) items
    ORDER BY kind, name
$$;
