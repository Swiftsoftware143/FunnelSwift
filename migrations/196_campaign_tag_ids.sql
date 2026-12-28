-- Campaign lead-tag binding (kanban t_9bccda81).
--
-- A FunnelSwift campaign can carry the tag(s) lead capture stamps onto leads, exactly like
-- web_to_lead_configs.tag_ids. Until now the lead tag lived only in the campaign's description
-- text ("Lead tag: XX - Sponsor") and could only be set from the console — the API had no field
-- and the campaign row no column. This adds the column so the API can read and write it.
ALTER TABLE campaigns ADD COLUMN IF NOT EXISTS tag_ids uuid[] NOT NULL DEFAULT '{}'::uuid[];
