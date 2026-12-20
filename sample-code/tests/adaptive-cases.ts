const write = (path: string, content: string) => ({ name: "write", args: { path, content } });

// Fixed, synthetic inputs. The provider must see the workflow and the actual second tool result.
export const adaptiveCases = [
  {
    family: "professional", prompt: "Revenue report for signed sales", guidance: "Reconcile subtotals",
    first: write("sales.csv", "amount\n312\n-330\n"),
    second: { name: "csv_aggregate", args: { path: "sales.csv", column: "amount" } },
    expected: '"sum":"-18"',
  },
  {
    family: "legal", prompt: "Legal contract notice clause", guidance: "Establish jurisdiction",
    first: write("terms.txt", "Notice\nThirty days required."),
    second: { name: "citation_check", args: { path: "terms.txt", quote: "Thirty days required." } },
    expected: '"line":2',
  },
  {
    family: "office", prompt: "Excel spreadsheet cell round trip", guidance: "Inventory inputs",
    first: { name: "xlsx_write", args: { path: "cells.xlsx", rows: [["Revenue"], [312]] } },
    second: { name: "xlsx_read", args: { path: "cells.xlsx" } },
    expected: '"value":"Revenue"',
  },
  {
    family: "web", prompt: "Website browser snapshot cart quantity", guidance: "Record initial page state",
    first: write("cart.html", '<p id="cart">7 items</p><p>99 items</p>'),
    second: { name: "html_extract", args: { path: "cart.html", selector: "#cart" } },
    expected: '"text":"7 items"',
  },
  {
    family: "code", prompt: "Python code evaluate 104 * 3 - 330", guidance: "Reproduce the issue",
    first: { name: "calculator", args: { op: "multiply", a: "104", b: "3" } },
    second: { name: "calculator", args: { op: "subtract", a: "312", b: "330" } },
    expected: '"result":"-18"',
  },
];
