-- 206_lead_spam_hold.sql — spam hold for the public form doors (kanban t_78dcb220).
--
-- A submission scored as spam by the shared form guard (two or more links, a throwaway email
-- domain, or repeated text) is still SAVED, flagged `spam_held`, so the workspace can review it
-- in the Spam view; it never triggers an owner alert, a webhook, an activity entry or a CoreSwift
-- sync. Additive only; existing rows default to not held.

ALTER TABLE public.leads ADD COLUMN IF NOT EXISTS spam_held boolean NOT NULL DEFAULT false;
ALTER TABLE public.leads ADD COLUMN IF NOT EXISTS spam_reason text;
CREATE INDEX IF NOT EXISTS leads_spam_held_idx ON public.leads (tenant_id, created_at DESC) WHERE spam_held;

ALTER TABLE public.support_requests ADD COLUMN IF NOT EXISTS spam_held boolean NOT NULL DEFAULT false;
ALTER TABLE public.support_requests ADD COLUMN IF NOT EXISTS spam_reason text;
