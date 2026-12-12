# Story Template

Stories use the User Story Template (Agentic), sections 0 to 21, with these adaptations for a single-user desktop app (also in CLAUDE.md).

| Section | Adaptation |
| --- | --- |
| 0 Metadata | IDs `DPS-<nnn>`; reviewer Nilesh; compliance controls `N/A` |
| 4 Codebase anchors | Branch is the epic branch `epic/E<n>-<slug>` (one PR per epic) |
| 8.1 API contract | Rust public API (signatures) and, for device stories, HID packet layouts |
| 8.2 Database | File formats on the SD card and in the app's support folder |
| 8.3 Events | `DeviceEvent` and other channel messages |
| 9 RBAC | `N/A`, single user; list the macOS permissions the story needs |
| 10 UI spec | Link the design canvas frame |
| 14 Observability | `tracing` log events only; no metrics or alerts |
| 18 Rollout | Beta from `dev` first; risky features behind a setting that defaults off; rollback is restore from backup |
| 21 Done | "Verified on Nilesh's Mac with the beta build", plus a hardware run where labelled `needs-hardware` |

Stories start as Draft (sections 0 to 3 and outline ACs) and are filled to Ready when their epic starts.

---

# User Story Template (Agentic)


---

> **How to use this template**  
>  Fill every section. Mark `N/A` with a one-line reason if truly not applicable — do not delete sections. Placeholders in `[brackets]` must be replaced before the story is considered "Ready." Inline examples are shown in _italics_ and should be deleted once you fill in real content.

## 0. Story Metadata

Field| Value  
---|---  
Story ID|  _SAS-RCSA-142_  
Title| [short, action-oriented]  
Epic / Initiative| [link]  
Parent PRD| [link]  
Priority| [P0 / P1 / P2]  
Size estimate| [XS / S / M / L] — if L, split it  
Target release| [version / milestone]  
Author| [name]  
Reviewers| [PM, EM, Tech Lead, Security]  
Compliance controls touched| [SCF-IAC-01, UCF-C-1234, …]  
Status| [Draft / Ready / In Progress / In Review / Done]  
  
## 1. User Story

**As a** [user role]  
**I want to** [action/goal]  
**So that** [benefit/value]

## 2. Problem Statement

Describe the current problem or gap in 3-5 sentences. Include: who is affected, how often, business/compliance impact, and what happens if we don't build this.

## 3. Scope

### In Scope

  * [Specific capability or API]

  * [UI screen or component]

  * [Data/state change]

### Out of Scope

  * [Related feature handled later]

  * [Explicit boundary that future readers might assume is included]

## 4. Context & Codebase Anchors

### Repo / service

  * **Repo:** [org/repo]

  * **Service / workspace:** [path]

  * **Stack:** [language, framework, DB, runtime versions]

  * **Branch naming:** `feat/[STORY-ID]-[slug]`

### Read these first (agent primes on these)

List 5-10 files. Keep it tight.

  * `path/to/file1.ts` — [why it matters]

  * `path/to/file2.ts` — [why it matters]

  * `CLAUDE.md` (repo root) — conventions

### Expected change surface

  * **Modify:** `path/a.ts`, `path/b.ts`

  * **Create:** `path/new.ts`, `path/new.test.ts`

  * **Migrations:** `db/migrations/[YYYY_MM_DD]_[slug].sql`

### Patterns to follow

  * [Pattern name] — see `path/example.ts` (lines X-Y)

  * [Another pattern] — see `path/example2.ts`

### Do NOT touch

  * [Paths or directories out of bounds for this story]

### Conventions

Follow `/CLAUDE.md` for: commit format, logging style, test naming, type patterns, error handling.

## 5. Tech Stack & Constraints

  * **Languages / versions:** [e.g., Node 20, TS 5.4, Python 3.12]

  * **Required libraries:** [e.g., Prisma, Zod, React Query]

  * **Libraries to avoid:** [e.g., do not introduce new state-management libs]

  * **Performance budget:** [p95 latency, bundle size delta, DB query count]

  * **Browser / device targets (if UI):** [list]

## 6. Functional Requirements

Numbered, testable statements. Each should map to at least one Acceptance Criterion.

  * **FR-1:** The system must …

  * **FR-2:** The system must …

  * **FR-3:** The system must …

## 7. Non-Functional Requirements

  * **Performance:** [p95 response < Xms at Y RPS]

  * **Availability:** [SLA target]

  * **Security:** [authn/authz, encryption at rest/in transit, input validation]

  * **Compliance:** [data residency, audit logging, PII handling]

  * **Accessibility:** [WCAG 2.1 AA if UI]

  * **Observability:** [required metrics/logs/traces — see Section 15]

## 8. Data Contracts

### 8.1 API contract

Define every new or changed endpoint. Paste actual schemas.
    
    
    POST /api/v1/[resource]
    Request body (JSON):
    {
      "field1": "string (required, max 255)",
      "field2": "uuid (required)",
      "field3": "enum [A|B|C] (optional, default A)"
    }
    
    Response 201:
    {
      "id": "uuid",
      "status": "string",
      "createdAt": "ISO-8601"
    }
    
    Response 400: { "code": "VALIDATION_ERROR", "details": [...] }
    Response 403: { "code": "FORBIDDEN", "message": "..." }

### 8.2 Database changes

DDL, not prose.
    
    
    ALTER TABLE kcsa_assessment
      ADD COLUMN review_context JSONB NOT NULL DEFAULT '{}';
    
    CREATE INDEX idx_kcsa_review_status ON kcsa_assessment(status, tenant_id);

Migration strategy: [online / with downtime / backfill plan].

### 8.3 Events (if event-driven)
    
    
    Event: kcsa.assessment.reviewed
    Payload:
    {
      "assessmentId": "uuid",
      "reviewerId": "uuid",
      "reviewType": "INTERNAL_REVIEWER | RISK_MANAGER",
      "decision": "APPROVED | RETURNED",
      "remarks": "string|null",
      "occurredAt": "ISO-8601"
    }

### 8.4 State machine (if applicable)

From state| Event| Guard| To state  
---|---|---|---  
DRAFT| submit| maker role| PENDING_INTERNAL_REVIEW  
PENDING_INTERNAL_REVIEW| approve| internal reviewer role| PENDING_RISK_MANAGER_REVIEW  
PENDING_INTERNAL_REVIEW| return| internal reviewer role| DRAFT  
PENDING_RISK_MANAGER_REVIEW| approve| risk manager role| APPROVED  
PENDING_RISK_MANAGER_REVIEW| return| risk manager role| DRAFT  
  
## 9. RBAC / Authorization Matrix

Role| Action| Scope| Allowed?  
---|---|---|---  
Maker| create assessment| own tenant| Yes  
Maker| submit for review| own assessment| Yes  
Internal Reviewer| approve| assigned assessment| Yes  
Internal Reviewer| edit fields| any| No  
Risk Manager| final approve| assigned assessment| Yes  
Other tenant user| any| cross-tenant| No (404)  
  
Cross-tenant behavior: [return 404, never 403, to avoid leaking existence].

## 10. UI / UX Spec

 _If backend-only, write "N/A — backend-only" and skip to Section 11._

  * **Figma frames:** [link with frame IDs]

  * **Component library:** [e.g., shadcn/ui, internal design system `@sastrum/ui`]

  * **Copy (verbatim):**

    * Banner title: "You are reviewing this assessment as Internal Reviewer"

    * Button: "Review Assessment"

    * Error on submit fail: "We couldn't submit your review. Try again or contact support."

  * **States required:**

    * Empty / initial

    * Loading

    * Populated (happy path)

    * Error

    * Read-only (when role ≠ editable)

  * **Keyboard behavior:** [tab order, Enter to submit, Esc to close dialog]

  * **Accessibility:**

    * All interactive elements reachable by keyboard

    * ARIA labels for dialog, banner

    * Color contrast ≥ 4.5:1

    * Screen reader announces role context on load

  * **Responsive breakpoints:** [mobile ≥320, tablet ≥768, desktop ≥1024]

## 11. Acceptance Criteria (BDD with concrete data)

Each AC must be testable. Use real IDs and payloads, not placeholders.

### AC-1: Maker submits assessment for review (happy path)

**Given** a user `user_maker_01` with role Maker is assigned to assessment `assess_abc123` in tenant `tenant_bsn`  
**And** the assessment is in state `DRAFT` with Steps 2-4 completed  
**When** the user accepts the declaration on Step 5 and clicks "Send for Review"  
**Then** the API returns `200 OK` with `{ "status": "PENDING_INTERNAL_REVIEW" }`  
**And** an event `kcsa.assessment.reviewed` is emitted with `decision: null, reviewType: null` (transition event)  
**And** the UI redirects to `/kcsa/list`  
**And** an audit log entry is written with `actor=user_maker_01, action=submit, assessmentId=assess_abc123`

### AC-2: Internal Reviewer sees banner and read-only form

**Given** `user_reviewer_02` has role Internal Reviewer and is assigned to `assess_abc123`  
**And** `assess_abc123` is in state `PENDING_INTERNAL_REVIEW`  
**When** the user opens the assessment  
**Then** a blue banner is shown with text "You are reviewing this assessment as Internal Reviewer"  
**And** all form fields have the `readonly` attribute  
**And** the footer shows a "Review Assessment" button  
**And** no "Save Draft" button is visible

### AC-3: Return for revision flow

**Given** an assessment in state `PENDING_INTERNAL_REVIEW`  
**When** the reviewer selects "Return for Revision" with remarks "Please clarify control CSC-12"  
**Then** the state transitions to `DRAFT`  
**And** when the maker reopens the assessment, a red banner displays "Returned: Please clarify control CSC-12"

### AC-4: Cross-tenant access denied

**Given** `user_other_tenant_99` belongs to `tenant_xyz`  
**When** the user attempts `GET /api/v1/kcsa/assess_abc123`  
**Then** the API returns `404 Not Found` with `{ "code": "NOT_FOUND" }`  
**And** no data from `tenant_bsn` leaks in the response

### AC-5: [edge case — concurrent reviews, stale state, etc.]

## 12. Test Matrix

Every row maps to an AC. Agent writes test files from this.

Test ID| Type| Maps to AC| Input / setup| Expected output| Notes  
---|---|---|---|---|---  
TC-1.1| Unit| AC-1| `submitForReview(makerId, assessmentId)` with valid draft| Returns new state `PENDING_INTERNAL_REVIEW`| Mock repo  
TC-1.2| Integration| AC-1| POST endpoint with valid payload + maker JWT| 200, DB state updated, event emitted| Testcontainer Postgres  
TC-2.1| Component| AC-2| Render `<AssessmentPage>` with reviewerContext=INTERNAL_REVIEWER| Banner visible, fields readonly| React Testing Library  
TC-3.1| E2E| AC-3| Full Playwright flow: maker → submit → reviewer → return → maker sees banner| Red banner with remarks shown| Playwright  
TC-4.1| Security| AC-4| Cross-tenant GET request| 404, no leak of resource metadata| Contract test  
TC-5.1| Perf| NFR| 100 concurrent submissions| p95 < 300ms, no DB deadlocks| k6 load test  
TC-6.1| A11y| UI NFR| axe-core scan of assessment page| Zero violations at WCAG AA| axe + Playwright  
TC-7.1| Negative| —| Submit with missing declaration| 400 VALIDATION_ERROR|   
TC-7.2| Negative| —| Reviewer tries to approve assessment in DRAFT state| 409 INVALID_STATE|   
  
**Coverage target:** ≥ 85% line coverage on new/modified files. No drop in overall coverage.

**Fixtures / test data location:** `tests/fixtures/kcsa/`.

## 13. Error Handling

Every error the system can produce. Agents will map these to thrown exceptions / response bodies.

Code| HTTP| When thrown| Message to user| Logged?  
---|---|---|---|---  
`VALIDATION_ERROR`| 400| Request body fails schema| "Some fields are invalid" + details| Yes, INFO  
`FORBIDDEN`| 403| Role check fails| "You don't have permission"| Yes, WARN  
`NOT_FOUND`| 404| Resource missing OR cross-tenant| "Not found"| Yes, INFO  
`INVALID_STATE`| 409| State transition not allowed| "This action isn't available right now"| Yes, WARN  
`INTERNAL_ERROR`| 500| Unhandled| "Something went wrong"| Yes, ERROR + trace  
  
## 14. Observability Contract

### Logs (structured)

  * `kcsa.review.submitted` — fields: `assessmentId, makerId, tenantId, durationMs`

  * `kcsa.review.completed` — fields: `assessmentId, reviewerId, decision, reviewType`

  * `kcsa.review.failed` — fields: `assessmentId, errorCode, reason`

### Metrics

  * `kcsa_review_submitted_total{tenant, outcome}` — counter

  * `kcsa_review_latency_seconds{endpoint}` — histogram (p50/p95/p99)

  * `kcsa_review_state_transitions_total{from_state, to_state}` — counter

### Traces

  * Span: `kcsa.review.submit` with attributes `assessmentId, role, tenantId`

  * Span: `kcsa.review.authorize`

  * Span: `kcsa.review.persist`

### Alerts

  * p95 latency > 500ms for 5 min → page on-call

  * Error rate > 2% for 10 min → page

  * State transition count drops to 0 for 30 min during business hours → warn

## 15. Security & Compliance

### Threat model (STRIDE summary)

  * **Spoofing:** JWT required, verified on every request.

  * **Tampering:** Assessment state changes only via documented state machine; no direct field edits in reviewer roles.

  * **Repudiation:** Audit log writes for every state transition (actor, timestamp, before/after).

  * **Information disclosure:** Cross-tenant returns 404. No reviewer identity leak to maker beyond role label.

  * **DoS:** Rate limit 10 submissions/min per user.

  * **Elevation:** Role assignment only by Tenant Admin; cannot self-assign.

### Data classification

  * Assessment body: **Confidential** (client risk posture)

  * Reviewer remarks: **Confidential**

  * User identifiers: **Internal** (not PII per se but tenant-scoped)

### Audit trail

Required fields on every state change: `actor_id, actor_role, action, resource_id, tenant_id, before_state, after_state, ip, user_agent, timestamp`.

### Compliance mapping

  * Maps to control: [e.g., SCF-IAC-10 (segregation of duties), SCF-MON-01 (audit logging)]

## 16. Dependencies

  * **Services:** [notification-service for review notifications, audit-service for logging]

  * **External APIs:** [none / list]

  * **Infra:** [Postgres 15, Redis for idempotency keys]

  * **Other stories:** [blocked by SAS-AUTH-088, blocks SAS-RCSA-150]

## 17. Risks & Assumptions

### Risks

  * [Description] → **Mitigation:** [action] → **Owner:** [name]

### Assumptions

  * [Prerequisite we're treating as true. If false, story is blocked.]

## 18. Rollout Plan

  * **Feature flag:** `kcsa_reviewer_banner_v2` (default OFF)

  * **Migration:** Online, backward-compatible (new column has default, old code ignores it).

  * **Canary:** Enable for `tenant_bsn` first (7 days), then `tenant_internal`, then all.

  * **Rollback:** Flag off reverts UI; schema remains (no data loss). If schema rollback needed, run `[path to down migration]`.

  * **Communication:** Announce to tenant admins 3 days before enabling.

## 19. Agent Briefing

This section is written FOR the coding agent. It should stand on its own if the rest of the doc is available for reference.

  * **Primary goal:** Implement the behaviour described in Sections 6, 8, 11. Do not exceed scope.

  * **Start by reading:** the files in Section 4 in order. Confirm understanding of current state machine and review.service.ts before writing code.

  * **Work plan:**

    1. Draft test files from Section 12 (tests first).

    2. Write minimum code to pass tests.

    3. Run lint, typecheck, tests locally — must be green.

    4. Update docs listed in Section 21.

    5. Draft PR description using Section 20 format.

  * **Do not:**

    * Refactor unrelated code.

    * Modify files listed under "Do NOT touch" in Section 4.

    * Introduce new libraries without flagging in PR description.

    * Bypass the state machine with direct DB updates.

  * **If blocked:** Stop and post a comment on the story listing the ambiguities. Do not guess on authorization, data contracts, or state transitions.

### PR description template
    
    
    ## Story
    [Story ID + link]
    
    ## Summary
    [1-3 sentences of what changed]
    
    ## Changes
    - [bulleted list of key files and what they do]
    
    ## Tests
    - [which ACs are covered, coverage %, test types run]
    
    ## Out of scope / follow-ups
    - [anything noticed but not fixed, linked to new tickets]
    
    ## Deployment notes
    - Feature flag: [name, default state]
    - Migrations: [yes/no, online/offline]
    - Rollback: [steps]

## 20. Definition of Ready (before work starts)

  * All sections filled or explicitly marked N/A with reason

  * Schemas in Section 8 are final and signed off

  * AC in Section 11 uses real example data, not placeholders

  * UI spec or "N/A — backend-only" in Section 10

  * Test matrix has at least one row per AC

  * Security + Compliance section reviewed by security owner

  * Agent dry-run: coding agent was asked "what's ambiguous?" and all gaps addressed

  * Story estimated at M or smaller (split if larger)

## 21. Definition of Done

  * All AC met and verified in staging

  * All tests in the matrix written, passing, and meeting coverage target

  * Lint, typecheck, security scan (SAST), a11y scan clean

  * Observability instrumentation in place (logs/metrics/traces verified in staging)

  * Feature flag created and defaulted OFF

  * Migrations applied and verified

  * Documentation updated: API docs, runbook if applicable, CHANGELOG

  * PR reviewed and merged

  * Deployed to staging; UAT signed off

  * Canary enabled; metrics healthy for 24h before full rollout

  * Audit log entries verified for every state transition

> **How to use this template**  
>  Fill every section. Mark `N/A` with a one-line reason if truly not applicable — do not delete sections. Placeholders in `[brackets]` must be replaced before the story is considered "Ready." Inline examples are shown in _italics_ and should be deleted once you fill in real content.
