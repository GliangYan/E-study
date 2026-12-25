import { useParams } from 'react-router';
import { PracticeStartPage } from './PracticeStartPage';
import { PracticeSessionPage } from './PracticeSessionPage';
import './practice.css';

export function PracticePage() {
  const { id } = useParams();
  return id ? <PracticeSessionPage key={id} id={id} /> : <PracticeStartPage />;
}
