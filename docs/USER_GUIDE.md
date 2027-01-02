# FunnelSwift User Guide

FunnelSwift is a lead generation and affiliate management platform. Capture leads from multiple sources — manual entry, mobile card scanning, web forms, and API integration. This guide follows the console sidebar, top to bottom, so you can read along while looking at the screen.

## Overview (daily)

### Dashboard

Your workspace's home screen. It shows today's leads and activity at a glance.

### Leads

- **Add lead** — manual entry with name, email, phone, company, source and tags.
- **Edit lead** — change fields, add optional fields, update tags.
- **Lead stages** — New → Contacted → Qualified → Converted → Lost (see *Lead Stages* below).
- **Spam view** — press **Spam** beside the search box to see submissions held as spam (two or more links, a throwaway inbox, or repeated text). Held entries are saved there instead of your leads, never alert you, never fire a webhook and never sync to CoreSwift. Delete the ones you don't want from that view.

**Form protection** — every public form (Kinetic card forms, funnel pages, web-to-lead snippets and the contact form) carries a hidden trap field and a submit timer: a form filled by a script is answered with the normal thank-you and never stored. Each connection may send five form submissions an hour. Card and funnel pages on funnelswift.net or kntcrd.com also show a small Cloudflare human check.

### Analytics

Your cards' and campaigns' performance numbers.

### Insights

Account-level signals surfaced from your activity.

## Landing Pages

Open **Lead Capture > Landing Pages**.

1. Press **+ New page**, choose your business type and pick a template.
2. Name the page. The name also makes its link.
3. Tap any part of the preview to edit it. Change words, pictures, colors and buttons, and add, move or hide blocks. Your draft saves itself.
4. Finish anything listed under **Before you publish**, then press **Publish**.

The page lives on the same address as your funnels: your own domain, or your subdomain. Leads from its form arrive in Leads and go to CoreSwift like any funnel's. **Search and sharing** sets the title, description and share picture, and can hide the page from search engines. **After they send the form** adds a Claim reward button for one IncentiveSwift campaign. **Save as template** keeps your page to start others from.

Password, age gate, QR code and closing the form stay on the **Funnels** screen. To turn a simple funnel page into a full page, press **Edit page** there, then **Build this page from a template**.

## Workspace & Brand

### Funnels

Your capture funnels.

### Lead Forms

**What is web-to-lead?** Embed a JavaScript snippet on your external website. When a visitor fills out a form, the data is automatically captured and stored as a lead in your FunnelSwift workspace.

**Setup steps**
1. Open **Lead Forms** in the sidebar.
2. Click **+ New Config** and fill in:
   - **Name** — descriptive name (e.g. "Website Contact Form")
   - **Default Source** — how to label captured leads (default: "Web Form")
   - **Auto-tag** — optional tag to apply to all captured leads
   - **Rate Limit** — max submissions per hour (default: 100)
3. Click the **link icon (🔗)** on your config to get the embed code.
4. If you don't have an API key, create one in **Settings**.
5. Replace `YOUR_FULL_API_KEY_HERE` in the embed code with your actual API key.
6. Paste the code on your website just before `</body>`.

**Field mapping** — the snippet auto-detects form fields: `email`/`e-mail`, `name`/`full_name`, `first_name`/`fname`, `last_name`/`lname`, `phone`/`tel`/`telephone`, `company`/`organization`, `message`/`notes`/`comment`, `website`/`url`, `title`/`position`, `linkedin`/`social`, `address`. Unknown fields pass through as extra data.

**Duplicate handling** — if the email already exists in your workspace, the system returns success but does not create a duplicate. Duplicates are logged for review.

**API endpoint** — direct POST: `POST https://funnelswift.net/api/v1/web-to-lead` (requires `api_key`, optional `config_id`, and form fields).

### Kinetic Cards

Kinetic cards are your digital business cards, bio-links, landing pages and micro pages.

**Kinetic 2 editor (templates).** The sidebar's **Kinetic 2 editor** (under Kinetic Cards) builds a card from a template instead of from layout blocks.

- **Start from a template** — pick a card type (Business Card, Bio Link, Micro Page, Starter, Blank Canvas, Events, Forms & Booking, Offers & Reviews), pick a template and give the card a name. The editor opens with a live preview beside it, drawn by the same renderer your visitors see.
- **Edit** — Heading (name, job title, company, one line, about, photo), Main button (label, kind, address), Look (theme, one brand colour, another template of the same card type) and Sections (click a row to edit it, arrows or drag to move it, × to remove it, "+ Add a button or section" to add from the picker: call, text, email, website, booking, a reward, another card and more).
- **Save, draft, publish** — Save checks the card and puts it live at `kntcrd.com/YOUR-USERNAME/YOUR-CARD-SLUG`; Save draft keeps work without changing the live card; Publish sends the draft live; Change address sets the slug. A card that fails a check is not saved and lists its problems.
- **Card data (JSON)** — every field of the card as data (block content included) with Apply JSON.
- Classic layout-block cards on **My Cards** keep their own editor; a Kinetic 2 card has no Blocks tab.

**Calendar link block.** On a classic layout-block card the *Calendar link* block is one **Book a time** button that opens your workspace's CoreSwift booking page — there is no Google, Outlook, Calendly or Cal.com link to paste. It uses the CoreSwift connection saved in Integrations; the optional *Link* field overrides where the button points.

**Custom code (header / footer / body).** On a paid plan, you can drop your own code into each card — a chatbot, an accessibility (ADA) widget, or any other HTML or JavaScript embed.

- **Three slots per card** — open a card and choose the **Custom code** tab, then paste into **Header code**, **Body code** and **Footer code**. Header and footer sit at the top and bottom of the card; body code sits around your content. The card's own content stays exactly as it is — custom code is added around it, never in place of it.
- **Scripts are allowed** — a chatbot or ADA widget is a `<script>` tag, so it runs. Each block runs inside its own **sandbox** (an isolated frame), so it cannot reach the rest of the page, your other cards, or the admin console.
- **Paid plans only** — the Custom code tab is marked 🔒 PRO on the free plan.
- **Custom code only appears on your custom domain.** It renders only when the card is opened on your own verified custom domain — never on the `*.kntcrd.com` subdomain or the shared link. Your code is kept safe either way; it is simply hidden until the card is opened on your own domain.

**Cookie banner.** Each card can show its own cookie-consent banner, turned on or off per card. Open a card and find the **Cookie banner** box in the editor.

- **Per-card toggle** — tick *Show a cookie banner to visitors* to show one, untick to hide it. It only affects that one card.
- **Privacy link (optional)** — paste the URL of your privacy policy. The banner's **Privacy Policy** link uses it; leave it blank and it links to the policy you set in **Library → Legal**.
- **What the visitor sees** — a full-width banner fixed to the bottom of the page with **Accept** and **Decline**. It appears on first visit and disappears as soon as they choose. Their choice is remembered for that page only, so it does not come back on every reload.
- **No bleed between pages** — turning it on, or a visitor's choice, on one card never affects another card or another account.

**Share image & link previews.** When a card link is pasted into Facebook, X, iMessage, WhatsApp or LinkedIn, the preview picture comes from the first thing the card has, in this order:

1. **Share image** — the card's **Search** tab. This one always wins.
2. **The photo on the page** — the first picture a block carries (hero photo, Image block, portrait block, business card photo).
3. **Your profile picture**, then your **logo** (Email Branding), then the site's Open Graph image (SEO).
4. **An automatic picture of the page** — when none of the above is set, a 1200 × 630 preview is drawn from the card's own title, one supporting line, its colours and its profile picture (or its title's first letter). It is served at `/api/v1/public/card-preview/<card-slug>.png` on the card's address and used as the page's `og:image`.

FunnelSwift's own marketing artwork is never used as the fallback. Social apps cache previews: after changing the picture, re-scrape the link (Facebook Sharing Debugger → *Scrape Again*); saving the card changes the automatic preview's address so it refreshes on its own.

### Campaigns

Your campaigns. A campaign can carry a **lead tag**, stamped on every lead it captures. Set it in
the campaign editor's **Lead tag** box — tick one or more of your tags, or tick none to leave leads
untagged.

### Campaign links

Shareable links for your campaigns.

### Tags

Organize leads by category.

### Tag Groups

Tags can be grouped into: Source, Status, Events, Services, Engagement, Custom.

### Tag Automation

Automatic tagging rules — apply tags to leads by rule.

### Lead Stages

New → Contacted → Qualified → Converted → Lost.

### Card Scanner

Scan business cards via camera (OCR) and import phone contacts in bulk — search, select, and batch upload.

### Inbox

Your messages.

### Workspaces

Add, rename, switch and set the default workspace.

### My Affiliate

Earn a commission by referring people to the SwiftSoftware products. When a lead that flows through your account upgrades to a paid plan in any Swift product, you're credited — every upgrade, forever, no expiry.

- **No separate login** — your existing account is your affiliate account.
- **Opt in** from the Affiliate section of your portal, accept the terms, and you're auto-approved.
- **Payout rate** is tied to your plan (Free 20% → Agency 50%).

For the full, plain-language guide see **AFFILIATE_GUIDE.md**.

### Products to Promote

The SwiftSoftware products you can promote, each with its own commission.

### Affiliates

The affiliates you work with (and their status).

## Library

### Legal

Your legal text — campaign rules, privacy policy, terms of service, affiliate disclosure, GDPR notice and cookie consent — is stored **once** for your whole account, in **Library → Legal**. Every public page, lead form and email reads it automatically, so there is nothing to paste into each page.

- **Store once, inherit** — new cards, forms and emails pick up your saved text automatically.
- **One edit point** — change the default and every page and email that has not been changed individually updates at once. No redeploy.
- **An override if you need one** — a single card or form can carry its own text; everything else keeps the account default.
- **Who edits what** — the account owner sets the default. A team member can set their *own* override, which applies to the pages they own and falls back to the default otherwise.
- **At the point of use** — a visitor opens your legal text in a pop-up on the page. The *cookie banner* is a separate, per-card setting (see **Kinetic Cards → Cookie banner**): it is turned on per card, uses your `cookie_consent` wording, and links to your privacy policy. Each document also has a link to its one shared page you can hand out.

New accounts start with sample text ready to edit — save it to make it yours.

### Playbooks

Your playbooks.

## Developer & Account

### Integrations

Connect FunnelSwift to the other SwiftSoftware products (and third parties).

### Webhooks

Your outbound webhooks — send events to your own endpoints.

### MCP

Connect your AI tools. FunnelSwift's MCP door at `app.funnelswift.net/mcp` accepts your workspace's own API key.

### Settings

Your workspace settings. **Email branding** lives here: every transactional email your workspace sends can carry **your** logo and display name instead of the app's.

- **Brand display name** — the name printed at the top of the message.
- **Brand colour** — the rule under the header.
- **Logo** — a PNG, JPEG, GIF or WebP, up to 2 MB. It sits above every message, so pick one that still reads small (about 56 px tall).

How it behaves:

- Branding is **per workspace**, and it applies to *every* transactional email — the sign-in details sent to a new user, and password-reset mail. The header is added by the renderer, so you do not have to edit any template to get it.
- A message body may also use `{{brand_name}}` and `{{logo_url}}` if you want the branding inline.
- **Nothing changes until you set it.** A workspace with no branding sends exactly the mail it always sent.
- The very first email of a brand-new account goes out before that account has had a chance to set a logo, so it carries the app's own identity.
- Removing the logo keeps your display name and colour (they are separate fields).

### Upgrade

Change your plan. Plans are managed by admins with configurable features and limits:

- **Every new account starts on a free plan**, assigned by the signup handler itself.
- **Changing plan is an admin action** — if you need a paid plan, use this screen to file the request (an admin moves you onto it).
- **There is no in-app checkout.** FunnelSwift integrates no payment provider, so no payment is taken in this screen; a plan request is recorded for an admin to action.

### Do Not Mail

Your suppression list — addresses that must not be mailed.

**Shared consent checks (shadow)** sit at the bottom of the same screen. Before a message is
queued and again just before it goes out, FunnelSwift asks the shared do-not-contact service
whether this person may be contacted on that channel for that reason. Each workspace is checked
under its own consent record, so one workspace's opt-out list never affects another. A new
workspace gets its own consent record automatically — no setup step. The newest
answers show the address, the channel and reason, which check it was (before queueing / just
before sending) and what came back:

- **Allowed** — the person's permission is on record.
- **Logged only (shadow)** — no permission is on record yet; the answer is recorded and the
  message still went out (shadow stage).
- **Stopped** — a person who opted out, a hard bounce or a spam complaint always stops the
  message, even in shadow; a check that cannot be made stops it too (nothing leaves unchecked).

To record an opt-out or a correction, add the address under **Stop mailing an address** on the
same screen; the very next check for that address follows the list. **Allow again** lifts it.

### Compliance

Account compliance.

### Support

File a help request. It is answered by a person.

### Accessibility (ADASwift)

Each page has its own opt-in accessibility settings in the editor's **Accessibility (ADASwift)** box, next to the cookie banner settings:

- **Show the accessibility toolbar to visitors** — the public page loads ADASwift's toolbar (contrast, text size, reading guide, spacing, text-to-speech). Off by default; set per page. No code to paste.
- **Show the "WCAG 2.1 AA Checked by ADASwift" badge** — a small badge shown only while this page's latest automated scan is finished with no findings. A page with findings, an unfinished check or a failed check shows no badge.
- **How the check works** — saving a live page asks ADASwift to scan the page's public address with axe against WCAG 2.1 A/AA. The box shows passed / findings to fix / failed. An automated scan of one page is not a legal certification; fix the findings for real compliance.
