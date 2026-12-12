# Wiki Compilation Reference Templates

Normative reference templates for **SPEC-DWIKI-001** (§4.3, §7.8.10, §7.9, FR-WGEN-78, FR-API-25).
Adapted from RAGFlow (62210c651, api/db/init_data/compilation_templates/wiki.yaml and wiki/*.yaml) and wired end-to-end into **both** Phase 1 MAP and Phase 5 REFINE (closing the upstream RAGFlow gap where instruction/example were ignored by incremental REFINE).

| File | preset_id | Domain topic | Role |
|---|---|---|---|
| [wiki-base.yaml](wiki-base.yaml) | *(base schema)* | all | Default 8 entity types, 7 relation types, claim/concept schemas, global rules, and topic (Mode B) default |
| [presets/general.yaml](presets/general.yaml) | general | general | Zero-config default encyclopedic article template |
| [presets/engineering.yaml](presets/engineering.yaml) | engineering | engineering | Technical design / RFC / engineering docs skeleton |
| [presets/product.yaml](presets/product.yaml) | product | product | Product spec / PRD / onboarding & feature narrative skeleton |
| [presets/brand.yaml](presets/brand.yaml) | brand (group: marketing) | marketing | Brand voice, tonal principles, stylistic guidance, Do/Don't matrix |
| [presets/market.yaml](presets/market.yaml) | market (group: marketing) | marketing | Competitor analysis, positioning, features, pricing |
| [presets/user_interview.yaml](presets/user_interview.yaml) | user_interview | product | User research takeaways, goals, structured feedback, resources |

## Wiring rules in the fork

1. wiki_config.wiki_preset defaults to general. Valid values: general | engineering | product | brand | market | user_interview | custom. (Legacy alias marketing resolves to market.)
2. wiki-base.yaml supplies default entity.fields, relation.fields, claim.fields, concept.fields, and global_rules to Phase 1 MAP unless overridden by wiki_config.custom_entity_types or wiki_config.custom_relation_types.
3. The selected preset's instruction and example are injected into Phase 5 REFINE unless overridden by wiki_config.content_instructions or wiki_config.page_structure_example.
4. All templates are **strictly subordinate** to compiler grounding (AR-2, AR-5, FR-WGEN-23, FR-WGEN-24): sections in example with no supporting chunks MUST be omitted rather than fabricated, and every non-heading paragraph MUST emit <ref c="cNNN"/>.
