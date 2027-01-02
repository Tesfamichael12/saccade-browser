# Saccade for Python

A small library without dependencies. It runs the `saccade` program, which must be installed first.

```python
from saccade_browser import Session, StepFailed

with Session() as page:
    print(page.open("localhost:8000/shop.html", goal="checkout"))
    page.click("button:Add", near="Notebook 2", expect={"name": "Cart (1)"})
    for row in page.table(1):
        print(row)
    print(page.receipt()["tokens"])
```

A step that does not give the expected result raises `StepFailed`. Its `name` is one of the
[error names](../docs/protocol.md#errors). A step such as paying raises `ApprovalNeeded`: show it to a
person, and repeat it with `approve=problem.code` only when they agree.

Run the tests from the main folder:

```bash
cargo build && PATH="$PWD/target/debug:$PATH" python3 -m unittest discover -s python/tests
```
