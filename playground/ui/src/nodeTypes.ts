// What the schema says about node types: a colour for each, and each property's kind.

import type { PropertyKind, Schema } from "./api";

// A categorical palette checked for the dark surfaces (lightness, chroma, colour-blind and normal-vision
// separation between neighbours, 3:1 contrast). Hues go to node types in schema order and are never generated;
// past eight, types share the grey. Every node also names its type in text, so colour is never the only cue.
const TYPE_COLOURS = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];
const OTHER_COLOUR = "#8f99a8";

export type TypeColours = Map<string, string>;

export function typeColours(schema: Schema | null): TypeColours {
  const names = schema?.nodeTypes.map((nodeType) => nodeType.name) ?? [];
  return new Map(names.map((name, index) => [name, TYPE_COLOURS[index] ?? OTHER_COLOUR]));
}

export function colourOf(colours: TypeColours, type: string): string {
  return colours.get(type) ?? OTHER_COLOUR;
}

export function propertyKind(schema: Schema | null, type: string, property: string): PropertyKind | undefined {
  return schema?.nodeTypes.find((nodeType) => nodeType.name === type)?.properties[property];
}

const NUMERIC_KINDS = new Set(["integer", "long", "double"]);

export function isNumeric(kind: PropertyKind | undefined): boolean {
  return kind !== undefined && NUMERIC_KINDS.has(kind);
}
