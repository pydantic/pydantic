from pydantic import BaseModel, PrivateAttr


def test_model_post_init_in_later_base_with_inherited_private_attrs() -> None:
    calls = []

    class Root(BaseModel):
        _p: int = PrivateAttr(default=0)

    class A(Root):
        pass

    class B(Root):
        def model_post_init(self, context):
            super().model_post_init(context)
            calls.append(type(self).__name__)

    class AB(A, B):
        pass

    class BA(B, A):
        pass

    AB()
    BA()
    assert calls == ['AB', 'BA']
