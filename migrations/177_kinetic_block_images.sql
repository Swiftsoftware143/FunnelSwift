-- 177_kinetic_block_images.sql
-- Pictures for a card's IMAGE block (David, 2026-12-12, kanban t_b89dfb6b).
--
-- WHY THE BYTES LIVE HERE. This container binds only its release binary and `migrations/`
-- (`docker inspect funnelswift`), so a file written at run time dies with the next `docker
-- restart` and no host webroot can serve it. The same reason `user_avatars` and the tenant logo
-- keep their bytes in Postgres: the picture survives a deploy because the database does.
--
-- ONE ROW PER SIZE. `variant_w = 0` is the ORIGINAL; every other row is one smaller width the
-- editor generated (`480`, `960`, `1440`). The public `srcset` only ever names a width the server
-- really holds, and the read route falls back to the original when a variant is missing, so a
-- half-uploaded set can never 404 a picture. The id is shared by every size of one picture and is
-- an unguessable uuid — that id is the whole of the read route's credential, exactly like the
-- profile picture (`GET /api/v1/auth/avatar/:user_id`).
--
-- ADDITIVE: new table, no existing row or writer is touched. No customer row is rewritten.

CREATE TABLE IF NOT EXISTS kinetic_block_images (
    id           uuid        NOT NULL,
    variant_w    integer     NOT NULL DEFAULT 0,
    tenant_id    uuid        NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    content_type varchar(100) NOT NULL,
    bytes        bytea       NOT NULL,
    width        integer     NOT NULL DEFAULT 0,
    height       integer     NOT NULL DEFAULT 0,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (id, variant_w)
);

-- The only lookup the read route makes is (id, variant_w) — covered by the primary key. The
-- tenant index serves the upload path's ownership check and deletion-by-workspace.
CREATE INDEX IF NOT EXISTS ix_kinetic_block_images_tenant
    ON kinetic_block_images (tenant_id, created_at DESC);

-- Tenant isolation, the same shape migration 170 gives every other tenant table. This table is
-- NEW, so 170's sweep (which ran before this file existed) cannot have covered it — the policy is
-- declared here, and 170's boot gate refuses any later tenant table that lacks one.
ALTER TABLE kinetic_block_images ENABLE ROW LEVEL SECURITY;
ALTER TABLE kinetic_block_images FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON kinetic_block_images;
CREATE POLICY tenant_isolation ON kinetic_block_images
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

-- The runtime role owns nothing and gets DML explicitly, like every other table in 170.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_funnelswift') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON kinetic_block_images TO app_funnelswift;
        RAISE NOTICE '177: granted DML on kinetic_block_images to app_funnelswift';
    ELSE
        RAISE NOTICE '177: app_funnelswift not created yet — scripts/arch/provision-app-role.sh grants it';
    END IF;
END
$$;
