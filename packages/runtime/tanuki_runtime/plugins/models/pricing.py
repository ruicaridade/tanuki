from collections.abc import Mapping
from decimal import Decimal

from genai_prices.types import ModelPrice
from pydantic_ai import ModelResponse


class Pricing:
    def __init__(self, prices: Mapping[str, ModelPrice]) -> None:
        self.prices = dict(prices)

    def cost(self, model: str, response: ModelResponse) -> Decimal | None:
        price = self.prices.get(model)

        if price is not None:
            return price.calc_price(usage=response.usage)["total_price"]

        try:
            return response.cost().total_price
        except LookupError, ValueError:
            return None
