import { useNavigate } from 'react-router';
import { Button, Result, Typography } from 'antd';

/**
 * What somebody sees who reached a page they hold no permission for. It says
 * what happened and nothing about the page: whether a page exists is not for
 * somebody without the permission for it to learn.
 */
export function ForbiddenPage() {
  const navigate = useNavigate();

  return (
    <Result
      status="403"
      title={<Typography.Title level={1}>没有权限</Typography.Title>}
      subTitle="你没有打开这个页面的权限。如果觉得不对，请联系管理员。"
      extra={
        <Button type="primary" onClick={() => void navigate('/home')}>
          返回首页
        </Button>
      }
    />
  );
}
