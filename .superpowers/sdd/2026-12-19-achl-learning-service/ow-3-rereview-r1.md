# OW3 re-review r1 (9dfad0d..9714aa7)
- I-1 ADDRESSED: oneshot.ts:453-455 rejects unless routeProfile(provider, model, latest rev) == input.profile.profileId == pkg.manifest.profile; internal-api.ts:174 maps solver_unpinned to 412; sweep goes through runFixture; sweep.test.ts covers revised-route and stale-profile, fixture calls now pass real profile.
- I-2 ADDRESSED: db.ts additive model_id; admin.ts PUT writes prov.model, model mismatch = termsChanged; releases.ts qualifiedRoutes requires model_id NULL or = p.model; final-fixes "I-2" test.
- M-1 ADDRESSED (internal-api.ts:383, untested). M-2 ADDRESSED (projector.ts binOf(128_000)). M-3 ADDRESSED (ponytail note). M-4 ADDRESSED (live-loop priced route, traffic rename). M-5 ADDRESSED (README). M-6 ADDRESSED (localOnly 422, achlEnabled seeding, README clause).
New breakage: none Critical/Important.
Out-of-scope: M-1/M-2/M-6 lack dedicated tests; e2e not run.
