import { useNavigate } from 'react-router';
import { Button, Typography } from 'antd';

export function NotFoundPage() {
  const navigate = useNavigate();

  return (
    <main className="page page--centered">
      <Typography.Title level={1}>页面不存在</Typography.Title>
      <Typography.Paragraph>这个地址不存在，或者内容已经被移动了。</Typography.Paragraph>
      <Button type="primary" onClick={() => void navigate('/')}>
        返回首页
      </Button>
    </main>
  );
}
