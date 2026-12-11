import { HTMLTable } from "@blueprintjs/core";
import { allExpanded, darkStyles, JsonView } from "react-json-view-lite";
import type { ParsedQuery } from "./api";

/** The viewer's parts mapped to our own classes (styles.css, "JSON tree"), instead of the library's theme. */
const treeStyle: typeof darkStyles = {
  ...darkStyles,
  container: "json",
  basicChildStyle: "json-row",
  childFieldsContainer: "json-children",
  label: "json-key",
  clickableLabel: "json-key json-clickable",
  punctuation: "json-punctuation",
  expandIcon: "json-toggle json-expand",
  collapseIcon: "json-toggle json-collapse",
  collapsedContent: "json-collapsed",
  nullValue: "json-null",
  undefinedValue: "json-null",
  numberValue: "json-number",
  stringValue: "json-string",
  booleanValue: "json-boolean",
  otherValue: "json-string",
};

/** What proxima-gql made of a query: the lexer's tokens on the left, the parser's syntax tree on the right, with
 * every level open and each one collapsible. */
export function ParsedView({ parsed }: { parsed: ParsedQuery }) {
  return (
    <div className="parsed">
      <section className="parsed-tokens">
        <h4 className="parsed-title">Tokens ({parsed.tokens.length})</h4>
        <HTMLTable compact striped className="mono">
          <thead>
            <tr>
              <th>#</th>
              <th>token</th>
              <th>text</th>
              <th>bytes</th>
            </tr>
          </thead>
          <tbody>
            {parsed.tokens.map((token, i) => (
              <tr key={i}>
                <td>{i}</td>
                <td>{token.token}</td>
                <td>{token.text}</td>
                <td>
                  {token.start}..{token.end}
                </td>
              </tr>
            ))}
          </tbody>
        </HTMLTable>
      </section>
      <section className="parsed-tree">
        <h4 className="parsed-title">Syntax tree</h4>
        <div className="mono">
          <JsonView data={parsed.tree} shouldExpandNode={allExpanded} style={treeStyle} clickToExpandNode />
        </div>
      </section>
    </div>
  );
}
