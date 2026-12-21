/** Drive exactly the same Metal tree. Every row stays mounted in React. */
import { memo, type ReactElement, useEffect, useMemo, useState } from "react";
import { ScrollView, Text, View } from "../../src/index.ts";
import { createStore, type Store, useSelected, useStore } from "../../src/store/index.ts";

export const strategies = [
  "parent",
  "memo",
  "selector",
  "keyed",
  "memo-groups",
  "keyed-groups",
] as const;
export type Strategy = (typeof strategies)[number];

export interface QueueState {
  selectedId: string;
  alerts: boolean;
}

export function buildId(index: number): string {
  return String(1041 + index);
}

interface QueueProps {
  strategy: Strategy;
  ids: string[];
  onRow: () => void;
  onReady: () => void;
}

interface RowProps {
  id: string;
  selected: boolean;
  select: (id: string) => void;
  onRow: () => void;
}

/** Each strategy builds the same row with just one component and one handler per build. */
function row(id: string, selected: boolean, press: () => void, onRow: () => void): ReactElement {
  onRow();
  return (
    <View
      testID={id}
      onPress={press}
      accessibilityState={{ selected }}
      style={{ height: 36, padding: 8, backgroundColor: selected ? "#c6eff8" : "#ffffff" }}
    >
      <Text style={{ fontSize: 14, color: "#101114" }}>Build #{id}</Text>
    </View>
  );
}

function Row({ id, selected, select, onRow }: RowProps): ReactElement {
  return row(id, selected, () => select(id), onRow);
}

const MemoRow = memo(Row);

// Fixed membership for this workload. Regrouping a mutable list by position would remount rows.
function groupsOf(ids: string[]): string[][] {
  const groups: string[][] = [];
  for (let start = 0; start < ids.length; start += 50) groups.push(ids.slice(start, start + 50));
  return groups;
}

interface GroupProps extends Pick<RowProps, "select" | "onRow"> {
  ids: string[];
  selected?: string;
}

const MemoGroup = memo(function Group({ ids, selected, select, onRow }: GroupProps) {
  return ids.map((id) => (
    <MemoRow key={id} id={id} selected={selected === id} select={select} onRow={onRow} />
  ));
});

function MemoGroups({ ids, selected, select, onRow }: GroupProps): ReactElement {
  const groups = useMemo(
    () => groupsOf(ids).map((group) => ({ group, members: new Set(group) })),
    [ids],
  );
  return (
    <>
      {groups.map(({ group, members }) => (
        <MemoGroup
          key={group[0]}
          ids={group}
          selected={selected && members.has(selected) ? selected : undefined}
          select={select}
          onRow={onRow}
        />
      ))}
    </>
  );
}

function Alerts({ enabled, toggle }: { enabled: boolean; toggle: () => void }): ReactElement {
  return (
    <View testID="alerts" onPress={toggle} style={{ padding: 8 }}>
      <Text style={{ fontSize: 14, color: "#006883" }}>{enabled ? "Alerts on" : "Alerts off"}</Text>
    </View>
  );
}

function ParentQueue({ strategy, ids, onRow }: QueueProps): ReactElement {
  const [selected, select] = useState(ids[0]);
  const [alerts, setAlerts] = useState(true);
  const Each = strategy === "memo" ? MemoRow : Row;
  return (
    <>
      <Alerts enabled={alerts} toggle={() => setAlerts((value) => !value)} />
      <ScrollView testID="builds" style={{ flex: 1 }}>
        {strategy === "memo-groups" ? (
          <MemoGroups ids={ids} selected={selected} select={select} onRow={onRow} />
        ) : (
          ids.map((id) => (
            <Each key={id} id={id} selected={selected === id} select={select} onRow={onRow} />
          ))
        )}
      </ScrollView>
    </>
  );
}

interface StoreRowProps extends Pick<RowProps, "id" | "onRow"> {
  store: Store<QueueState>;
}

function SelectorRow({ store, id, onRow }: StoreRowProps): ReactElement {
  const selected = useStore(store, (s) => s.selectedId === id);
  return row(id, selected, () => store.setState({ selectedId: id }), onRow);
}

function KeyedRow({ store, id, onRow }: StoreRowProps): ReactElement {
  const selected = useSelected(store, "selectedId", id);
  return row(id, selected, () => store.setState({ selectedId: id }), onRow);
}

function KeyedGroup({
  ids,
  store,
  onRow,
}: Omit<StoreRowProps, "id"> & { ids: string[] }): ReactElement[] {
  return ids.map((id) => <KeyedRow key={id} store={store} id={id} onRow={onRow} />);
}

function StoreAlerts({ store }: { store: Store<QueueState> }): ReactElement {
  const enabled = useStore(store, (s) => s.alerts);
  return <Alerts enabled={enabled} toggle={() => store.setState((s) => ({ alerts: !s.alerts }))} />;
}

function StoreQueue({ strategy, ids, onRow }: QueueProps): ReactElement {
  const [store] = useState(() => createStore({ selectedId: ids[0] ?? "", alerts: true }));
  const Each = strategy === "keyed" ? KeyedRow : SelectorRow;
  return (
    <>
      <StoreAlerts store={store} />
      <ScrollView testID="builds" style={{ flex: 1 }}>
        {strategy === "keyed-groups"
          ? groupsOf(ids).map((group) => (
              <KeyedGroup key={group[0]} store={store} ids={group} onRow={onRow} />
            ))
          : ids.map((id) => <Each key={id} store={store} id={id} onRow={onRow} />)}
      </ScrollView>
    </>
  );
}

export function Queue(props: QueueProps): ReactElement {
  const { onReady, strategy } = props;
  // Child subscriptions must be installed before timing the first press.
  useEffect(() => onReady(), [onReady]);
  const List =
    strategy === "parent" || strategy === "memo" || strategy === "memo-groups"
      ? ParentQueue
      : StoreQueue;
  return (
    <View style={{ flex: 1, backgroundColor: "#ffffff", padding: 8 }}>
      <List {...props} />
    </View>
  );
}
