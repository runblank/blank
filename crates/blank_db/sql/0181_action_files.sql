-- An edit to a file with a time: {"kind": "sheet", "path": "k3f9x2abq7wz/Prices.xlsx",
-- "steps": [{"tool": "set_cell", "arguments": {}}], "hash": "...", "after": "..."}. `hash` is
-- what the file held when the edit was prepared, and `after` what it held once it was made. A
-- path that isn't a full one is inside the workspace's folder of files.
ALTER TABLE blank_core.proposals
    ADD COLUMN file jsonb CHECK (jsonb_typeof(file) = 'object'),
    ADD CONSTRAINT proposals_file_at CHECK (file IS NULL OR run_at IS NOT NULL);
