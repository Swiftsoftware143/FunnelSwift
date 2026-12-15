"use strict";

// ── VIEW ROUTER ──
const viewRenderers = {
  cardAnalytics: renderCardAnalytics,
  cardUtmBuilder: renderCardUtmBuilder,
  cardLocations: renderCardLocations,
  workspaces: renderWorkspaces,
  dashboard: renderDashboard,
  team: renderTeam,
  myAccount: renderMyAccount,
  portfolio: renderPortfolio,
  plans: renderPlans,
  planAdmin: renderPlanAdmin,
  leads: renderLeads,
  tags: renderTags,
  library: renderLibrary,
  affiliates: renderAffiliates,
  affiliateProducts: renderAffiliateProducts,
  affiliatePayouts: renderAffiliatePayouts,
  // David's Affiliate Leads screen: the API shipped 2026-09-28 with no way in.
  affiliateLeads: renderAffiliateLeads,
  // David's bar: *"I should be able to do everything in the admin panel."* These two had a backend
  // and no screen at all — the tier screen was missing entirely (a "Calculate tier" button with no
  // tiers to calculate against) and the commission-group backend had no way in.
  commissionGroups: renderCommissionGroups,
  rateBands: renderRateBands,
  affiliateReports: renderAffiliateReports,
  emailTemplates: renderEmailTemplates,
  campaigns: renderCampaigns,
  webhooks: renderWebhooks,
  integrations: renderIntegrations,
  providerKeys: renderProviderKeys,
  apiKeys: renderApiKeys,
  mcp: renderMcp,
  superAdmin: renderSuperAdmin,
  systemTags: renderSystemTags,
  // The reader for the emails the public /download-app "Notify me" form captures (Super Admin: the
  // rows belong to no tenant).
  mobileInterest: renderMobileInterest,
  tagGroups: renderTagGroups,
  tenants: renderTenants,
  emailBranding: renderEmailBranding,
  doNotMail: renderDoNotMail,
  leadCapture: renderLeadCapture,
  settings: renderSettings,
  siteSettings: renderSiteSettings,
  tagRules: renderTagRules,
  checkoutSessions: renderCheckoutSessions,
  planRequests: renderPlanRequests,
  invoices: renderInvoices,
  supportRequests: renderSupportRequests,
  feedback: renderFeedback,
};

async function renderView() {
  const container = document.getElementById('view-container');
  if (!container) return;
  const fn = viewRenderers[STATE.view] || renderDashboard;
  try {
    container.innerHTML = '<div class="empty"><div class="icon">⏳</div><div class="title">Loading...</div></div>';
    const html = await fn();
    container.innerHTML = html;
    bindView(STATE.view);
    mountWiredPanels(STATE.view);
    // FS-10 (kanban queue): the console switches views in JS without touching the path
    // or the hash, so the inline guide's own path matching can never follow it. Tell the
    // widget which screen is open, on every render.
    if (window.inlineGuidePage) window.inlineGuidePage(STATE.view);
  } catch(e) {
    container.innerHTML = `<div class="empty"><div class="icon">⚠️</div><div class="title">Error</div><div class="desc">${x(e.message)}</div></div>`;
  }
}

// ── Init ──
(async function init() {
  if (TOKEN) await loadUser();
  if (TOKEN) wsLoadList();
  renderApp();
  // kanban cron-1019: put the count of waiting plan asks on the sidebar label before the operator
  // has to think of opening the screen. Fire-and-forget: a failure here must not delay the console.
  refreshPlanRequestBadge();
  // The same for a customer's help request: it is answered by a person, so the person has to know
  // it is there. Painted from its own cached read, so the two counts can never disagree.
  refreshSupportBadge();
  // Re-check while the console stays open (kanban cron-1020): a buying request that arrives between
  // page loads now shows up on its own, within one interval, instead of waiting for a reload.
  setInterval(() => { if (TOKEN) { refreshPlanRequestBadge(); refreshSupportBadge(); } }, 45000);
  // A reload mid-impersonation must not silently swallow the banner: the operator needs to see
  // which account this session belongs to and the control that hands their own session back.
  if (localStorage.getItem(IMP_ORIGINAL_KEY)) {
    showImpBanner(USER && (USER.name || USER.company || USER.email));
  }
})();
