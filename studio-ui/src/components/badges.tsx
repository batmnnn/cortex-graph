import type { LifecycleState, MasteryState, NodeRecord, NodeType } from "../types";
import {
  LIFECYCLE_COLOR,
  LIFECYCLE_LABEL,
  MASTERY_COLOR,
  MASTERY_LABEL,
  NODE_TYPE_COLOR,
  NODE_TYPE_LABEL,
} from "../lib/ontology";
import { Badge } from "./ui";

export function TypeBadge({ type }: { type: NodeType }) {
  return <Badge color={NODE_TYPE_COLOR[type]}>{NODE_TYPE_LABEL[type]}</Badge>;
}

export function MasteryBadge({ state }: { state: MasteryState }) {
  return <Badge color={MASTERY_COLOR[state]}>{MASTERY_LABEL[state]}</Badge>;
}

export function LifecycleBadge({ state }: { state: LifecycleState }) {
  return <Badge color={LIFECYCLE_COLOR[state]}>{LIFECYCLE_LABEL[state]}</Badge>;
}

export function NodeIdentity({ node, large = false }: { node: NodeRecord; large?: boolean }) {
  return (
    <div className="min-w-0">
      <div className={large ? "font-display text-[26px] leading-tight text-paper" : "truncate font-display text-[18px] leading-tight text-paper"}>
        {node.display_name}
      </div>
      <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
        <TypeBadge type={node.node_type} />
        <MasteryBadge state={node.mastery_state} />
        <LifecycleBadge state={node.lifecycle_state} />
        {node.domain_tag && <span className="font-mono text-[11px] text-mist">{node.domain_tag}</span>}
      </div>
    </div>
  );
}
