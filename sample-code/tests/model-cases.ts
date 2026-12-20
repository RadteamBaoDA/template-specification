// Inline inputs keep this live model check independent of the scripted provider and filesystem.
export const modelCases = [
  {family: "professional", question: "Revenue report. Net sales after a sale of 312 and refund of 330. Use calculator.", answer: -18},
  {family: "legal", question: "Legal contract. Initial notice was 12 days. The latest amendment supersedes it with 31 days. How many days apply?", answer: 31},
  {family: "office", question: "Excel spreadsheet text export. Sum detail rows across all sheets including hidden sheets. Sheet A detail 40, subtotal 40. Hidden Sheet B detail 12.", answer: 52},
  {family: "web", question: "Website browser snapshots. Cart quantity before click 12, after click 17. By how much did the quantity increase?", answer: 5},
  {family: "code", question: "Python code. Compute f(3) where def f(x): return 104 * x - 330. Use calculator.", answer: -18},
].map(({family, question, answer}) => ({
  family, answer, prompt: question + ' Return only the signed integer, without explanations or formatting.',
}));
