import type { PolicyExplain, PolicySpec, SimulatePolicyDecisionInput } from "./types.js";

export interface PolicyDraft {
  spec: PolicySpec;
  warnings: string[];
}

export interface PolicyValidationResult {
  valid: boolean;
  errors: string[];
}

const ETH_SEND_TRANSACTION = "eth_sendTransaction";
const ADDRESS_REGEX = /0x[a-fA-F0-9]{40}/;
const SELECTOR_REGEX = /0x[a-fA-F0-9]{8}/;

function parseNat(source: string): bigint | undefined {
  const match = source.match(/\b\d[\d_]*\b/);
  if (!match) {
    return undefined;
  }

  const compact = match[0].replaceAll("_", "");
  try {
    return BigInt(compact);
  } catch {
    return undefined;
  }
}

function emptyPolicy(): PolicySpec {
  return {
    rules: [],
    conditionSets: [],
    aggregations: [],
  };
}

function buildTransferDraft(input: string): PolicyDraft {
  const normalized = input.toLowerCase();
  const address = input.match(ADDRESS_REGEX)?.[0];
  const amount = parseNat(input);
  const warnings: string[] = [];

  if (!address) {
    throw new Error("Policy authoring could not find a recipient address (0x...).");
  }
  if (amount === undefined) {
    throw new Error("Policy authoring could not find an amount threshold.");
  }

  const escalate = normalized.includes("require approval") || normalized.includes("escalate");
  const action = normalized.includes("deny") ? "Deny" : "Allow";

  const spec = emptyPolicy();
  spec.rules.push({
    id: action === "Deny" ? "deny_transfer_to" : "allow_transfer_to",
    method: ETH_SEND_TRANSACTION,
    action,
    requireApproval: false,
    conditions: [
      {
        fieldSource: "Tx",
        field: "to",
        operator: "Eq",
        value: { kind: "Text", value: address },
      },
      {
        fieldSource: "Tx",
        field: "amount",
        operator: "Lte",
        value: { kind: "Nat", value: amount },
      },
    ],
  });

  if (escalate && action === "Allow") {
    spec.rules.push({
      id: "escalate_transfer_over_threshold",
      method: ETH_SEND_TRANSACTION,
      action: "Allow",
      requireApproval: true,
      conditions: [
        {
          fieldSource: "Tx",
          field: "to",
          operator: "Eq",
          value: { kind: "Text", value: address },
        },
        {
          fieldSource: "Tx",
          field: "amount",
          operator: "Gte",
          value: { kind: "Nat", value: amount },
        },
      ],
    });
    warnings.push("Escalation rule uses >= threshold semantics.");
  }

  return { spec, warnings };
}

function buildSelectorDraft(input: string): PolicyDraft {
  const normalized = input.toLowerCase();
  const selector =
    input.match(/selector\s*(0x[a-fA-F0-9]{8})/i)?.[1] ??
    input.match(SELECTOR_REGEX)?.[0];
  const address = input.match(ADDRESS_REGEX)?.[0];
  const amount = parseNat(input);
  const warnings: string[] = [];

  if (!selector) {
    throw new Error("Policy authoring could not find a selector (0x12345678).");
  }

  const spec = emptyPolicy();
  const baseConditions = [
    {
      fieldSource: "Tx" as const,
      field: "selector",
      operator: "Eq" as const,
      value: { kind: "Text" as const, value: selector },
    },
  ];

  if (address) {
    baseConditions.push({
      fieldSource: "Tx",
      field: "to",
      operator: "Eq",
      value: { kind: "Text", value: address },
    });
  }

  spec.rules.push({
    id: normalized.includes("deny") ? "deny_selector" : "allow_selector",
    method: ETH_SEND_TRANSACTION,
    action: normalized.includes("deny") ? "Deny" : "Allow",
    requireApproval: false,
    conditions: [...baseConditions],
  });

  if ((normalized.includes("escalate") || normalized.includes("require approval")) && amount !== undefined) {
    spec.rules.push({
      id: "escalate_selector_over_threshold",
      method: ETH_SEND_TRANSACTION,
      action: "Allow",
      requireApproval: true,
      conditions: [
        ...baseConditions,
        {
          fieldSource: "Tx",
          field: "amount",
          operator: "Gte",
          value: { kind: "Nat", value: amount },
        },
      ],
    });
    warnings.push("Escalation rule uses >= threshold semantics.");
  }

  return { spec, warnings };
}

export function validatePolicySpec(spec: PolicySpec): PolicyValidationResult {
  const errors: string[] = [];
  const seenRuleIds = new Set<string>();

  for (const rule of spec.rules) {
    if (!rule.id.trim()) {
      errors.push("rule.id must be non-empty");
    }
    if (!rule.method.trim()) {
      errors.push(`rule ${rule.id || "<empty>"}: method must be non-empty`);
    }
    if (seenRuleIds.has(rule.id)) {
      errors.push(`duplicate rule id: ${rule.id}`);
    }
    seenRuleIds.add(rule.id);

    for (const condition of rule.conditions) {
      if (!condition.field.trim()) {
        errors.push(`rule ${rule.id}: condition.field must be non-empty`);
      }
    }
  }

  return {
    valid: errors.length === 0,
    errors,
  };
}

export function draftPolicyFromNaturalLanguage(input: string): PolicyDraft {
  const normalized = input.toLowerCase();

  const draft = normalized.includes("selector") || normalized.includes("contract")
    ? buildSelectorDraft(input)
    : buildTransferDraft(input);

  const validation = validatePolicySpec(draft.spec);
  if (!validation.valid) {
    throw new Error(`Generated policy spec is invalid: ${validation.errors.join("; ")}`);
  }

  return draft;
}

export async function simulateDraftAgainstExistingPolicies(
  client: { simulatePolicyDecision(input: SimulatePolicyDecisionInput): Promise<PolicyExplain> },
  input: SimulatePolicyDecisionInput,
): Promise<PolicyExplain> {
  return client.simulatePolicyDecision(input);
}
