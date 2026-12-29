-- 199_lead_reward_claims_rls.sql — tenant-isolate the lead_reward_claims table (migration 197 added
-- the table without RLS, so the RLS gate refused to boot: "unprotected=lead_reward_claims").
ALTER TABLE public.lead_reward_claims ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.lead_reward_claims FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.lead_reward_claims;
CREATE POLICY tenant_isolation ON public.lead_reward_claims
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');
