import { useState } from 'react';

export type PlanStep = {
  step: string;
  status?: string;
};

type Props = {
  plan: readonly PlanStep[];
  activity: string;
};

function marker(status: PlanStep['status']) {
  switch (status) {
    case 'completed': return '✓';
    case 'inProgress': return '›';
    case 'pending': return '○';
    default: return '·';
  }
}

export function Progress({ plan, activity }: Props) {
  const [expanded, setExpanded] = useState(false);
  const current = plan.find(item => item.status === 'inProgress');
  const done = plan.filter(item => item.status === 'completed').length;
  const summary = current?.step || activity || (done === plan.length ? '计划已完成' : '任务计划');
  const label = `${done}/${plan.length}　${summary}`;

  return (
    <>
      <button
        className="summary"
        data-renderer="react"
        title={label}
        aria-expanded={expanded}
        onClick={event => {
          setExpanded(value => !value);
          const region = event.currentTarget.parentElement;
          if (region) region.scrollTop = 0;
        }}
      >
        {label}
      </button>
      <ol hidden={!expanded}>
        {plan.map((item, index) => (
          <li key={index} className={item.status === 'inProgress' ? 'current' : ''}>
            {marker(item.status)}  {item.step}
          </li>
        ))}
      </ol>
    </>
  );
}
