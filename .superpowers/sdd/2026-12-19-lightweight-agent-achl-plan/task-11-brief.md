### Task 11: Bind the Rust solver to Harness² in a separate fork

**Files:** In the experiment fork create harness2/substrate/rust_agent.py and tests/test_rust_agent.py. Modify harness2/cli/_common.py, harness2/config.py and harness2/benchmarks/{jobbench,lab,workbuddy}.py in that fork only.

**Interfaces:** Consume verified package and task inputs. Produce the existing BenchmarkAdapter execution outputs and score-free RunView. Reuse reference recursion, selection, report and judge.

- [ ] **1. Red** Test one known fixture for each family, stale profile and file identity, missing verdict versus numeric zero and hidden rubric markers. Assert k=1 finals-only selection differs from product rollback.
- [ ] **2. Confirm failure** Run `python -m unittest discover -s tests -p test_rust_agent.py` in the writable fork. Run the fork test on Linux before registering the rust_agent binding.
- [ ] **3. Implement** Map the CLI selection and namespace to the Rust launcher. Stage authorized files in distinct workspaces, translate JSONL events into bounded evaluation trajectories and route outputs to upstream paths. Build a separately pinned WorkBuddy runner image. Preserve judge routes and scoring.
- [ ] **4. Verify** Repeat `python -m unittest discover -s tests -p test_rust_agent.py`. Run the scripted demo in a fresh Linux directory with both modes at k=2. Require 2 tasks and 28 executions. Run the five family fixtures with a fake provider before any licensed or paid evaluation. Record unsupported upstream surfaces.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(eval): bind Rust solver to isolated Harness² trials`.

