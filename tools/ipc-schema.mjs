// int64 is an annotation, while explicit safe bounds protect JS numeric precision.
// Reject schemas lacking these bounds instead of silently ignoring the format.
function normalizeNumericFormats(value) {
  if (!value || typeof value !== "object") return;
  if (value.format === "uint8") {
    if (value.type !== "integer" || !Number.isInteger(value.minimum) || !Number.isInteger(value.maximum) ||
        value.minimum < 0 || value.maximum > 255 || value.minimum > value.maximum) {
      throw new Error("IPC uint8 requires explicit byte bounds");
    }
    delete value.format;
  }
  if (["int64", "uint64", "uint32", "uint"].includes(value.format)) {
    const integerType = value.type === "integer" || (Array.isArray(value.type) && value.type.length === 2 && value.type.includes("integer") && value.type.includes("null"));
    if (!integerType || !Number.isSafeInteger(value.minimum) || !Number.isSafeInteger(value.maximum) || value.minimum > value.maximum || (value.format.startsWith("uint") && value.minimum < 0)) {
      throw new Error("IPC integer requires explicit JavaScript-safe integer bounds");
    }
    delete value.format;
  }
  if (value.format === "double") {
    const numberType = value.type === "number" || (Array.isArray(value.type) && value.type.length === 2 && value.type.includes("number") && value.type.includes("null"));
    if (!numberType || !Number.isFinite(value.minimum) || !Number.isFinite(value.maximum) || value.minimum > value.maximum) {
      throw new Error("IPC double requires explicit finite numeric bounds");
    }
    delete value.format;
  }
  for (const child of Object.values(value)) normalizeNumericFormats(child);
}

// Ajv's standalone ESM output still references the Unicode length helper via CommonJS.
export function browserValidator(source) {
  const helper = 'require("ajv/dist/runtime/ucs2length").default';
  if (source.includes(helper)) {
    source = 'import lengthModule from "ajv/dist/runtime/ucs2length.js";\n' +
      source.replaceAll(helper, "lengthModule.default ?? lengthModule");
  }
  if (/\brequire\s*\(/.test(source)) throw new Error("Unsupported CommonJS dependency in browser validator");
  return source;
}

export function prepareRuntimeSchema(schema) {
  const result = structuredClone(schema);
  delete result.examples;
  normalizeNumericFormats(result);
  return result;
}
